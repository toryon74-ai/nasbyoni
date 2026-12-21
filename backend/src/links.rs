//! Liens de partage publics : un fichier ou un dossier accessible sans compte, par un lien.
//! Désactivé par défaut : un administrateur l'active quand il veut (Paramètres › Partage public).
//! Options : mot de passe, date d'expiration, nombre maximal de téléchargements.

use crate::{
    auth::{AdminUser, AuthUser},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{get, post, put},
    Json, Router,
};
use rand::Rng;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::{Component, PathBuf};

pub fn enabled(st: &AppState) -> bool {
    db::get_setting(&st.db(), "public_links").as_deref() == Some("1")
}

fn gone() -> ApiError {
    ApiError::not_found("lien invalide, désactivé ou expiré")
}

struct Link {
    id: String,
    path: String,
    owner_id: i64,
    password_hash: Option<String>,
    expires_at: Option<i64>,
    max_downloads: Option<i64>,
    downloads: i64,
    created_at: i64,
    enabled: bool,
}

fn get_link(st: &AppState, id: &str) -> Option<Link> {
    st.db()
        .query_row(
            "SELECT id,path,owner_id,password_hash,expires_at,max_downloads,downloads,created_at,enabled FROM shares_public WHERE id=?1",
            [id],
            |r| Ok(Link {
                id: r.get(0)?, path: r.get(1)?, owner_id: r.get(2)?, password_hash: r.get(3)?, expires_at: r.get(4)?,
                max_downloads: r.get(5)?, downloads: r.get(6)?, created_at: r.get(7)?, enabled: r.get::<_, i64>(8)? == 1,
            }),
        )
        .optional()
        .ok()
        .flatten()
}

fn secret(st: &AppState) -> String {
    let db = st.db();
    if let Some(s) = db::get_setting(&db, "link_secret") {
        return s;
    }
    let mut b = [0u8; 32];
    rand::thread_rng().fill(&mut b);
    let s = hex::encode(b);
    let _ = db::set_setting(&db, "link_secret", &s);
    s
}

/// Clé d'accès remise après le bon mot de passe (change si le mot de passe change).
fn key_for(st: &AppState, l: &Link) -> String {
    let mut h = Sha256::new();
    h.update(secret(st).as_bytes());
    h.update(b"|");
    h.update(l.id.as_bytes());
    h.update(b"|");
    h.update(l.password_hash.as_deref().unwrap_or("").as_bytes());
    hex::encode(h.finalize())
}

fn owner(st: &AppState, id: i64) -> Option<AuthUser> {
    st.db()
        .query_row("SELECT id,username,role,lang FROM users WHERE id=?1", [id], |r| {
            Ok(AuthUser { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, lang: r.get(3)?, totp_enabled: false })
        })
        .ok()
}

/// Lien utilisable ? (fonction activée, lien actif, pas expiré, propriétaire qui a toujours accès)
fn usable(st: &AppState, id: &str) -> ApiResult<(Link, PathBuf)> {
    if !enabled(st) || id.len() < 16 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(gone());
    }
    let l = get_link(st, id).ok_or_else(gone)?;
    if !l.enabled || l.expires_at.is_some_and(|e| e < db::now()) || l.max_downloads.is_some_and(|m| l.downloads >= m) {
        return Err(gone());
    }
    let base = crate::files::check_path(st, &l.path, true).map_err(|_| gone())?;
    let o = owner(st, l.owner_id).ok_or_else(gone)?;
    crate::files::authorize(st, &o, &base, false).map_err(|_| gone())?;
    Ok((l, base))
}

fn check_key(st: &AppState, l: &Link, k: Option<&str>) -> ApiResult<()> {
    if l.password_hash.is_none() {
        return Ok(());
    }
    match k {
        Some(k) if k == key_for(st, l) => Ok(()),
        _ => Err(ApiError::unauthorized("mot de passe requis")),
    }
}

/// Élément demandé à l'intérieur d'un dossier partagé (jamais au-dessus).
fn inside(base: &PathBuf, sub: Option<&str>) -> ApiResult<PathBuf> {
    let Some(sub) = sub.filter(|s| !s.is_empty()) else { return Ok(base.clone()) };
    let rel = std::path::Path::new(sub.trim_start_matches('/'));
    if !base.is_dir() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(ApiError::forbidden("accès refusé"));
    }
    let p = base.join(rel).canonicalize().map_err(|_| ApiError::not_found("introuvable"))?;
    if !p.starts_with(base) || p.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s.starts_with('.')
    }) {
        return Err(ApiError::forbidden("accès refusé"));
    }
    Ok(p)
}

fn name_of(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "partage".into())
}

// ------------------------------------------------------------------ public (sans compte)

#[derive(Deserialize)]
struct PubQ {
    k: Option<String>,
    p: Option<String>,
}

async fn pub_info(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<PubQ>) -> ApiResult<Json<Value>> {
    let (l, base) = usable(&st, &id)?;
    let locked = check_key(&st, &l, q.k.as_deref()).is_err();
    let meta = std::fs::metadata(&base)?;
    let mut v = json!({
        "name": name_of(&base), "dir": meta.is_dir(), "size": if meta.is_dir() { None } else { Some(meta.len()) },
        "password": l.password_hash.is_some(), "locked": locked, "expires_at": l.expires_at,
        "host": db::get_setting(&st.db(), "hostname").unwrap_or_else(|| "nasbyoni".into()),
    });
    if !locked && meta.is_dir() {
        let dir = inside(&base, q.p.as_deref())?;
        let mut items = vec![];
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') {
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
                items.push(json!({ "name": n, "dir": m.is_dir(), "size": m.len(), "mtime": mt }));
            }
        }
        items.sort_by(|a, b| (!a["dir"].as_bool().unwrap_or(false), a["name"].as_str().unwrap_or("").to_lowercase())
            .cmp(&(!b["dir"].as_bool().unwrap_or(false), b["name"].as_str().unwrap_or("").to_lowercase())));
        let rel = dir.strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
        v["path"] = json!(rel);
        v["items"] = json!(items);
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Unlock {
    password: String,
}

async fn pub_unlock(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    Json(u): Json<Unlock>,
) -> ApiResult<Json<Value>> {
    let keys = vec![format!("ip:{}", peer.ip()), format!("link:{id}")];
    crate::auth::check_locked(&keys)?;
    let (l, _) = usable(&st, &id)?;
    let Some(h) = &l.password_hash else { return Ok(Json(json!({ "k": "" }))) };
    if !crate::auth::verify_password(&u.password, h) {
        crate::auth::record_fail(&keys);
        return Err(ApiError::unauthorized("mot de passe incorrect"));
    }
    crate::auth::clear_fail(&keys[1..]);
    Ok(Json(json!({ "k": key_for(&st, &l) })))
}

async fn pub_download(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<PubQ>, headers: HeaderMap) -> ApiResult<Response> {
    let (l, base) = usable(&st, &id)?;
    check_key(&st, &l, q.k.as_deref())?;
    let p = inside(&base, q.p.as_deref())?;
    if p.is_dir() {
        return Err(ApiError::bad("choisissez un fichier"));
    }
    // un téléchargement compte une fois (pas à chaque morceau d'une reprise)
    let first = headers.get("range").and_then(|r| r.to_str().ok()).map(|r| r.starts_with("bytes=0-")).unwrap_or(true);
    if first {
        st.db().execute("UPDATE shares_public SET downloads=downloads+1 WHERE id=?1", [&l.id])?;
    }
    let mut r = crate::files::serve_file(&p, false, &headers).await?;
    r.headers_mut().insert("x-robots-tag", "noindex, nofollow".parse().unwrap());
    Ok(r)
}

// ------------------------------------------------------------------ gestion (connecté)

fn to_json(st: &AppState, l: &Link) -> Value {
    let owner = owner(st, l.owner_id).map(|o| o.username).unwrap_or_default();
    let now = db::now();
    let state = if !l.enabled { "off" } else if l.expires_at.is_some_and(|e| e < now) { "expired" }
        else if l.max_downloads.is_some_and(|m| l.downloads >= m) { "exhausted" } else { "on" };
    json!({
        "id": l.id, "path": l.path, "owner": owner, "password": l.password_hash.is_some(),
        "expires_at": l.expires_at, "max_downloads": l.max_downloads, "downloads": l.downloads,
        "created_at": l.created_at, "enabled": l.enabled, "state": state, "url": format!("/s/{}", l.id),
    })
}

async fn list(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let ids: Vec<String> = {
        let db = st.db();
        let mut s = db.prepare("SELECT id FROM shares_public WHERE ?1 OR owner_id=?2 ORDER BY created_at DESC")?;
        let v = s.query_map(params![u.is_admin(), u.id], |r| r.get(0))?.filter_map(|x| x.ok()).collect();
        v
    };
    let items: Vec<Value> = ids.iter().filter_map(|i| get_link(&st, i)).map(|l| to_json(&st, &l)).collect();
    Ok(Json(json!({ "enabled": enabled(&st), "items": items })))
}

#[derive(Deserialize)]
struct NewLink {
    path: String,
    password: Option<String>,
    expires_days: Option<i64>,
    max_downloads: Option<i64>,
}

async fn create(u: AuthUser, State(st): State<AppState>, Json(n): Json<NewLink>) -> ApiResult<Json<Value>> {
    if !enabled(&st) {
        return Err(ApiError::forbidden("les liens publics sont désactivés (Paramètres › Partage public)"));
    }
    if u.role == "readonly" {
        return Err(ApiError::forbidden("compte en lecture seule"));
    }
    let p = crate::files::check_path(&st, &n.path, true)?;
    crate::files::authorize(&st, &u, &p, false)?;
    if p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        return Err(ApiError::bad("impossible de partager un élément caché"));
    }
    let id: String = rand::thread_rng().sample_iter(&rand::distributions::Alphanumeric).take(22).map(char::from).collect();
    let pw = match n.password.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) if pw.len() < 4 => return Err(ApiError::bad("mot de passe trop court (4 caractères minimum)")),
        Some(pw) => Some(crate::auth::hash_password(pw).map_err(|e| ApiError::bad(e.to_string()))?),
        None => None,
    };
    let exp = n.expires_days.filter(|d| *d > 0).map(|d| db::now() + d.min(3650) * 86400);
    let maxd = n.max_downloads.filter(|m| *m > 0);
    st.db().execute(
        "INSERT INTO shares_public(id,path,owner_id,password_hash,expires_at,max_downloads,downloads,created_at,enabled) VALUES(?1,?2,?3,?4,?5,?6,0,?7,1)",
        params![id, p.to_string_lossy(), u.id, pw, exp, maxd, db::now()],
    )?;
    let l = get_link(&st, &id).ok_or_else(gone)?;
    Ok(Json(to_json(&st, &l)))
}

fn mine(st: &AppState, u: &AuthUser, id: &str) -> ApiResult<Link> {
    let l = get_link(st, id).ok_or_else(|| ApiError::not_found("lien introuvable"))?;
    if !u.is_admin() && l.owner_id != u.id {
        return Err(ApiError::forbidden("ce lien ne vous appartient pas"));
    }
    Ok(l)
}

#[derive(Deserialize)]
struct Patch {
    enabled: Option<bool>,
}
async fn update(u: AuthUser, State(st): State<AppState>, Path(id): Path<String>, Json(p): Json<Patch>) -> ApiResult<Json<Value>> {
    let l = mine(&st, &u, &id)?;
    if let Some(e) = p.enabled {
        st.db().execute("UPDATE shares_public SET enabled=?1 WHERE id=?2", params![e as i64, l.id])?;
    }
    Ok(Json(json!({ "ok": true })))
}
async fn remove(u: AuthUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let l = mine(&st, &u, &id)?;
    st.db().execute("DELETE FROM shares_public WHERE id=?1", [l.id])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Cfg {
    enabled: bool,
}
async fn set_config(_a: AdminUser, State(st): State<AppState>, Json(c): Json<Cfg>) -> ApiResult<Json<Value>> {
    db::set_setting(&st.db(), "public_links", if c.enabled { "1" } else { "0" })?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/links", get(list).post(create))
        .route("/links/config", put(set_config))
        .route("/links/:id", put(update).delete(remove))
        .route("/public/s/:id", get(pub_info))
        .route("/public/s/:id/unlock", post(pub_unlock))
        .route("/public/s/:id/dl", get(pub_download))
}
