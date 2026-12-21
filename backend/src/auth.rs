//! Comptes, sessions, rôles et double authentification (TOTP).

use crate::{
    cmd,
    db::{self, now},
    error::{ApiError, ApiResult},
    state::AppState,
};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    async_trait,
    extract::{FromRequestParts, Path, State},
    http::request::Parts,
    routing::{get, post, put},
    Json, Router,
};
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use totp_rs::{Algorithm, Secret, TOTP};

const SESSION_DAYS: i64 = 14;

#[derive(Clone, Debug, Serialize)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub lang: String,
    pub totp_enabled: bool,
}

impl AuthUser {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
    pub fn require_admin(&self) -> ApiResult<()> {
        if self.is_admin() {
            Ok(())
        } else {
            Err(ApiError::forbidden("réservé aux administrateurs"))
        }
    }
}

/// Utilisateur obligatoirement administrateur.
pub struct AdminUser(pub AuthUser);

fn token_from_parts(parts: &Parts) -> Option<String> {
    if let Some(h) = parts.headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if let Some(t) = h.strip_prefix("Bearer ") {
            return Some(t.trim().to_string());
        }
    }
    // (le cookie nb_token ne sert qu'à la passerelle des apps : l'API ne l'accepte pas,
    //  ce qui empêche une app malveillante d'appeler l'API à votre place)
    // ?token=... uniquement pour ce qu'un navigateur ne peut pas envoyer avec un en-tête :
    // WebSocket (terminal, console VM) et téléchargements directs. Jamais pour le reste de l'API.
    let path = parts.uri.path();
    let query_allowed = parts.method == axum::http::Method::GET
        && (path.ends_with("/files/download") || path.ends_with("/files/thumb") || path.ends_with("/auth/wallpaper") || path.ends_with("/terminal") || path.ends_with("/vnc")
            || (path.contains("/docker/containers/") && path.ends_with("/exec")));
    if !query_allowed {
        return None;
    }
    if let Some(q) = parts.uri.query() {
        for kv in q.split('&') {
            if let Some(t) = kv.strip_prefix("token=") {
                return Some(t.to_string());
            }
        }
    }
    None
}

pub fn user_from_token(st: &AppState, token: &str) -> Option<AuthUser> {
    let db = st.db();
    db.query_row(
        "SELECT u.id,u.username,u.role,u.lang,u.totp_enabled FROM sessions s JOIN users u ON u.id=s.user_id
         WHERE s.token=?1 AND s.expires_at>?2 AND s.pending_2fa=0",
        params![token, now()],
        |r| {
            Ok(AuthUser {
                id: r.get(0)?,
                username: r.get(1)?,
                role: r.get(2)?,
                lang: r.get(3)?,
                totp_enabled: r.get::<_, i64>(4)? == 1,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

#[async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let token = token_from_parts(parts).ok_or_else(|| ApiError::unauthorized("non connecté"))?;
        user_from_token(st, &token).ok_or_else(|| ApiError::unauthorized("session expirée"))
    }
}

#[async_trait]
impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let u = AuthUser::from_request_parts(parts, st).await?;
        u.require_admin()?;
        Ok(AdminUser(u))
    }
}

pub fn hash_password(pw: &str) -> anyhow::Result<String> {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .to_string())
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

fn new_token() -> String {
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

fn create_session(st: &AppState, user_id: i64, pending: bool) -> ApiResult<String> {
    let token = new_token();
    let db = st.db();
    db.execute("DELETE FROM sessions WHERE expires_at<?1", [now()])?;
    db.execute(
        "INSERT INTO sessions(token,user_id,expires_at,pending_2fa) VALUES(?1,?2,?3,?4)",
        params![
            token,
            user_id,
            now() + if pending { 300 } else { SESSION_DAYS * 86400 },
            pending as i64
        ],
    )?;
    Ok(token)
}

/// Cookie de session HttpOnly : utilisé uniquement par la passerelle des applications (port 8090).
fn session_cookie(token: &str) -> [(axum::http::HeaderName, String); 1] {
    [(
        axum::http::header::SET_COOKIE,
        format!("nb_token={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}", SESSION_DAYS * 86400),
    )]
}

fn validate_username(u: &str) -> ApiResult<()> {
    let reserved = [
        "root", "daemon", "bin", "sys", "admin_", "nobody", "www-data", "libvirt-qemu", "docker",
        "sshd", "messagebus", "systemd-network",
    ];
    let ok = !u.is_empty()
        && u.len() <= 32
        && u.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false)
        && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok || reserved.contains(&u) {
        return Err(ApiError::bad(
            "nom d'utilisateur invalide (minuscules, chiffres, - et _, commence par une lettre)",
        ));
    }
    Ok(())
}

fn validate_password(p: &str) -> ApiResult<()> {
    if p.chars().count() < 8 {
        return Err(ApiError::bad("le mot de passe doit faire au moins 8 caractères"));
    }
    if p.contains('\n') || p.contains(':') {
        return Err(ApiError::bad("le mot de passe ne peut pas contenir « : » ni de retour à la ligne"));
    }
    Ok(())
}

/// Crée / met à jour le compte Linux + Samba correspondant (pour SMB, FTP, SFTP).
pub async fn sync_system_user(st: &AppState, username: &str, password: Option<&str>) {
    if st.cfg.dev_mode {
        return;
    }
    let (code, _, _) = cmd::try_run("id", &["-u", username]).await;
    if code != 0 {
        let _ = cmd::run(
            "useradd",
            &["-M", "-g", "nasbyoni", "-G", "nasbyoni-sftp", "-s", "/usr/sbin/nologin", "-d", &st.cfg.data_root, username],
        )
        .await;
    }
    if let Some(pw) = password {
        let _ = cmd::run_stdin("chpasswd", &[], &format!("{username}:{pw}\n")).await;
        let _ = cmd::run_stdin("smbpasswd", &["-a", "-s", username], &format!("{pw}\n{pw}\n")).await;
        let _ = cmd::run("smbpasswd", &["-e", username]).await;
        crate::shares::set_webdav_password(st, username, pw).await;
    }
}

async fn delete_system_user(st: &AppState, username: &str) {
    if st.cfg.dev_mode {
        return;
    }
    let _ = cmd::run("smbpasswd", &["-x", username]).await;
    let _ = cmd::run("userdel", &[username]).await;
    crate::shares::remove_webdav_user(st, username).await;
}

// ---------------------------------------------------------------- setup

async fn setup_status(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let db = st.db();
    let n: i64 = db.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(Json(json!({
        "needs_setup": n == 0,
        "wizard_done": db::get_setting(&db, "wizard_done").as_deref() == Some("1"),
        "hostname": db::get_setting(&db, "hostname").unwrap_or_else(|| "nasbyoni".into()),
        "lang": db::get_setting(&db, "lang").unwrap_or_else(|| "fr".into()),
        "wallpaper": db::get_setting(&db, "wallpaper").unwrap_or_else(|| "aurora".into()),
        "version": crate::system::os_version(),
        "gateway_port": st.cfg.gateway_listen.rsplit(':').next().and_then(|p| p.parse::<u16>().ok()).unwrap_or(8090),
    })))
}

#[derive(Deserialize)]
struct SetupReq {
    username: String,
    password: String,
    hostname: Option<String>,
    lang: Option<String>,
    timezone: Option<String>,
}

async fn do_setup(State(st): State<AppState>, Json(mut r): Json<SetupReq>) -> ApiResult<impl axum::response::IntoResponse> {
    // les noms de compte servent aussi pour SMB/FTP : toujours en minuscules
    r.username = r.username.trim().to_lowercase();
    validate_username(&r.username)?;
    validate_password(&r.password)?;
    let lang = r.lang.clone().unwrap_or_else(|| "fr".into());
    let uid = {
        let db = st.db();
        let n: i64 = db.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        if n > 0 {
            return Err(ApiError::forbidden("le NAS est déjà configuré"));
        }
        db.execute(
            "INSERT INTO users(username,password_hash,role,lang,created_at) VALUES(?1,?2,'admin',?3,?4)",
            params![r.username, hash_password(&r.password)?, lang, now()],
        )?;
        // l'identifiant doit être lu avant toute autre écriture (sinon c'est celui du réglage)
        let uid = db.last_insert_rowid();
        db::set_setting(&db, "lang", &lang)?;
        uid
    };
    sync_system_user(&st, &r.username, Some(&r.password)).await;
    if let Some(h) = r.hostname.filter(|h| !h.is_empty()) {
        let _ = crate::system::set_hostname(&st, &h).await;
    }
    if let Some(tz) = r.timezone.filter(|t| !t.is_empty()) {
        let _ = crate::system::set_timezone(&st, &tz).await;
    }
    let token = create_session(&st, uid, false)?;
    Ok((session_cookie(&token), Json(json!({ "token": token }))))
}

/// Assistant de démarrage terminé ou passé : il ne s'affiche plus.
async fn wizard_done(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    db::set_setting(&st.db(), "wizard_done", "1")?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- login

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    password: String,
    code: Option<String>,
}

// ---------------------------------------------------------------- anti force brute

const MAX_FAILS: u32 = 8;
const WINDOW_SECS: i64 = 15 * 60;

fn fails() -> &'static std::sync::Mutex<std::collections::HashMap<String, (u32, i64)>> {
    static F: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (u32, i64)>>> = std::sync::OnceLock::new();
    F.get_or_init(Default::default)
}

/// Bloque une IP ou un compte après 8 échecs en 15 minutes.
pub(crate) fn check_locked(keys: &[String]) -> ApiResult<()> {
    let mut m = fails().lock().unwrap();
    let t = now();
    m.retain(|_, (_, since)| t - *since < WINDOW_SECS);
    for k in keys {
        if let Some((n, since)) = m.get(k) {
            if *n >= MAX_FAILS {
                let wait = (WINDOW_SECS - (t - since)).max(60) / 60;
                return Err(ApiError::new(
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    format!("trop de tentatives : réessayez dans {wait} min"),
                ));
            }
        }
    }
    Ok(())
}
pub(crate) fn record_fail(keys: &[String]) {
    let mut m = fails().lock().unwrap();
    for k in keys {
        let e = m.entry(k.clone()).or_insert((0, now()));
        e.0 += 1;
    }
    tracing::warn!("échec de connexion ({})", keys.join(", "));
}
pub(crate) fn clear_fail(keys: &[String]) {
    let mut m = fails().lock().unwrap();
    for k in keys {
        m.remove(k);
    }
}

async fn login(
    State(st): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    Json(r): Json<LoginReq>,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let keys = vec![format!("ip:{}", peer.ip()), format!("user:{}", r.username.to_lowercase())];
    check_locked(&keys)?;
    let res = login_inner(&st, r).await;
    match &res {
        Err(e) if e.status == axum::http::StatusCode::UNAUTHORIZED => record_fail(&keys),
        Ok(_) => clear_fail(&keys),
        _ => {}
    }
    res.map(|r| r.into_response())
}

async fn login_inner(st: &AppState, mut r: LoginReq) -> ApiResult<axum::response::Response> {
    r.username = r.username.trim().to_lowercase();
    use axum::response::IntoResponse;
    let st = st.clone();
    let row: Option<(i64, String, i64, Option<String>)> = st
        .db()
        .query_row(
            "SELECT id,password_hash,totp_enabled,totp_secret FROM users WHERE username=?1",
            [&r.username],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, hash, totp_on, secret)) = row else {
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        return Err(ApiError::unauthorized("identifiants incorrects"));
    };
    if !verify_password(&r.password, &hash) {
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        return Err(ApiError::unauthorized("identifiants incorrects"));
    }
    if totp_on == 1 {
        let Some(code) = r.code.filter(|c| !c.is_empty()) else {
            return Ok(Json(json!({ "need_2fa": true })).into_response());
        };
        let secret = secret.unwrap_or_default();
        if !check_totp(&secret, &r.username, &code) {
            return Err(ApiError::unauthorized("code 2FA incorrect"));
        }
    }
    let token = create_session(&st, id, false)?;
    Ok((session_cookie(&token), Json(json!({ "token": token }))).into_response())
}

async fn logout(_u: AuthUser, State(st): State<AppState>, parts: axum::http::HeaderMap) -> ApiResult<impl axum::response::IntoResponse> {
    if let Some(t) = parts
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
    {
        st.db().execute("DELETE FROM sessions WHERE token=?1", [t])?;
    }
    Ok((
        [(axum::http::header::SET_COOKIE, "nb_token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0".to_string())],
        Json(json!({ "ok": true })),
    ))
}

/// (Re)pose le cookie de la passerelle pour la session en cours.
async fn set_cookie(_u: AuthUser, headers: axum::http::HeaderMap) -> ApiResult<impl axum::response::IntoResponse> {
    let t = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .unwrap_or("")
        .trim()
        .to_string();
    Ok((session_cookie(&t), Json(json!({ "ok": true }))))
}

async fn me(u: AuthUser) -> Json<AuthUser> {
    Json(u)
}

#[derive(Deserialize)]
struct PwChange {
    old: String,
    new: String,
}

async fn change_password(u: AuthUser, State(st): State<AppState>, Json(r): Json<PwChange>) -> ApiResult<Json<Value>> {
    validate_password(&r.new)?;
    let hash: String = st.db().query_row("SELECT password_hash FROM users WHERE id=?1", [u.id], |r| r.get(0))?;
    if !verify_password(&r.old, &hash) {
        return Err(ApiError::bad("ancien mot de passe incorrect"));
    }
    st.db().execute(
        "UPDATE users SET password_hash=?1 WHERE id=?2",
        params![hash_password(&r.new)?, u.id],
    )?;
    sync_system_user(&st, &u.username, Some(&r.new)).await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Prefs {
    lang: Option<String>,
}

async fn set_prefs(u: AuthUser, State(st): State<AppState>, Json(p): Json<Prefs>) -> ApiResult<Json<Value>> {
    if let Some(l) = p.lang {
        if l != "fr" && l != "en" {
            return Err(ApiError::bad("langue inconnue"));
        }
        st.db().execute("UPDATE users SET lang=?1 WHERE id=?2", params![l, u.id])?;
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- bureau personnalisé (par compte)

async fn get_desktop(u: AuthUser, State(st): State<AppState>) -> Json<Value> {
    let v = db::get_setting(&st.db(), &format!("desk:{}", u.id)).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    Json(v)
}

async fn put_desktop(u: AuthUser, State(st): State<AppState>, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    let s = serde_json::to_string(&v)?;
    if !v.is_object() || s.len() > 32 * 1024 {
        return Err(ApiError::bad("réglages du bureau invalides"));
    }
    db::set_setting(&st.db(), &format!("desk:{}", u.id), &s)?;
    Ok(Json(json!({ "ok": true })))
}

fn wall_path(st: &AppState, uid: i64) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}/.nasbyoni/wallpapers/{uid}", st.cfg.data_root))
}

/// Fond d'écran personnel envoyé depuis l'ordinateur (image jusqu'à 20 Mo).
async fn post_wallpaper(u: AuthUser, State(st): State<AppState>, mut mp: axum::extract::Multipart) -> ApiResult<Json<Value>> {
    while let Some(f) = mp.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        let ct = f.content_type().unwrap_or("").to_string();
        let data = f.bytes().await.map_err(|e| ApiError::bad(e.to_string()))?;
        let ok = data.starts_with(&[0xFF, 0xD8, 0xFF]) || data.starts_with(b"\x89PNG") || (data.len() > 12 && &data[8..12] == b"WEBP");
        if !ok || !ct.starts_with("image/") {
            return Err(ApiError::bad("image JPEG, PNG ou WebP attendue"));
        }
        let p = wall_path(&st, u.id);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, &data)?;
        return Ok(Json(json!({ "url": format!("/api/auth/wallpaper?v={}", now()) })));
    }
    Err(ApiError::bad("aucune image"))
}

async fn get_wallpaper(u: AuthUser, State(st): State<AppState>) -> ApiResult<axum::response::Response> {
    let p = wall_path(&st, u.id);
    let data = std::fs::read(&p).map_err(|_| ApiError::not_found("pas de fond personnel"))?;
    let mime = if data.starts_with(b"\x89PNG") { "image/png" } else if data.len() > 12 && &data[8..12] == b"WEBP" { "image/webp" } else { "image/jpeg" };
    Ok(axum::response::Response::builder()
        .header("content-type", mime)
        .header("cache-control", "private, max-age=86400")
        .header("x-content-type-options", "nosniff")
        .body(axum::body::Body::from(data))
        .unwrap())
}

// ---------------------------------------------------------------- 2FA

fn totp_for(secret_b32: &str, account: &str) -> Option<TOTP> {
    let bytes = Secret::Encoded(secret_b32.to_string()).to_bytes().ok()?;
    TOTP::new(Algorithm::SHA1, 6, 1, 30, bytes, Some("nasbyoni".into()), account.to_string()).ok()
}

fn check_totp(secret: &str, account: &str, code: &str) -> bool {
    totp_for(secret, account)
        .and_then(|t| t.check_current(code.trim()).ok())
        .unwrap_or(false)
}

async fn totp_setup(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let secret = match Secret::generate_secret().to_encoded() {
        Secret::Encoded(s) => s,
        Secret::Raw(_) => return Err(ApiError::bad("génération du secret impossible")),
    };
    let t = totp_for(&secret, &u.username).ok_or_else(|| ApiError::bad("secret invalide"))?;
    st.db().execute(
        "UPDATE users SET totp_secret=?1, totp_enabled=0 WHERE id=?2",
        params![secret, u.id],
    )?;
    Ok(Json(json!({ "secret": secret, "otpauth_url": t.get_url() })))
}

#[derive(Deserialize)]
struct Code {
    code: String,
}

async fn totp_enable(u: AuthUser, State(st): State<AppState>, Json(c): Json<Code>) -> ApiResult<Json<Value>> {
    let secret: Option<String> =
        st.db().query_row("SELECT totp_secret FROM users WHERE id=?1", [u.id], |r| r.get(0))?;
    let secret = secret.ok_or_else(|| ApiError::bad("lancez d'abord la configuration 2FA"))?;
    if !check_totp(&secret, &u.username, &c.code) {
        return Err(ApiError::bad("code incorrect, vérifiez l'heure de votre téléphone"));
    }
    st.db().execute("UPDATE users SET totp_enabled=1 WHERE id=?1", [u.id])?;
    Ok(Json(json!({ "ok": true })))
}

async fn totp_disable(u: AuthUser, State(st): State<AppState>, Json(c): Json<Code>) -> ApiResult<Json<Value>> {
    let secret: Option<String> =
        st.db().query_row("SELECT totp_secret FROM users WHERE id=?1", [u.id], |r| r.get(0))?;
    if !check_totp(&secret.unwrap_or_default(), &u.username, &c.code) {
        return Err(ApiError::bad("code incorrect"));
    }
    st.db().execute("UPDATE users SET totp_enabled=0, totp_secret=NULL WHERE id=?1", [u.id])?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- gestion des utilisateurs (admin)

#[derive(Serialize)]
struct UserRow {
    id: i64,
    username: String,
    role: String,
    totp_enabled: bool,
    created_at: i64,
}

async fn list_users(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<UserRow>>> {
    let db = st.db();
    let mut s = db.prepare("SELECT id,username,role,totp_enabled,created_at FROM users ORDER BY id")?;
    let rows = s
        .query_map([], |r| {
            Ok(UserRow {
                id: r.get(0)?,
                username: r.get(1)?,
                role: r.get(2)?,
                totp_enabled: r.get::<_, i64>(3)? == 1,
                created_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct NewUser {
    username: String,
    password: String,
    role: String,
}

fn valid_role(r: &str) -> ApiResult<()> {
    if ["admin", "user", "readonly"].contains(&r) {
        Ok(())
    } else {
        Err(ApiError::bad("rôle inconnu (admin, user, readonly)"))
    }
}

async fn create_user(_a: AdminUser, State(st): State<AppState>, Json(mut n): Json<NewUser>) -> ApiResult<Json<Value>> {
    n.username = n.username.trim().to_lowercase();
    validate_username(&n.username)?;
    validate_password(&n.password)?;
    valid_role(&n.role)?;
    st.db()
        .execute(
            "INSERT INTO users(username,password_hash,role,created_at) VALUES(?1,?2,?3,?4)",
            params![n.username, hash_password(&n.password)?, n.role, now()],
        )
        .map_err(|_| ApiError::bad("ce nom d'utilisateur existe déjà"))?;
    sync_system_user(&st, &n.username, Some(&n.password)).await;
    crate::shares::apply(&st).await.ok();
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct EditUser {
    role: Option<String>,
    password: Option<String>,
    reset_2fa: Option<bool>,
}

async fn edit_user(
    AdminUser(me): AdminUser,
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(e): Json<EditUser>,
) -> ApiResult<Json<Value>> {
    let username: String = st
        .db()
        .query_row("SELECT username FROM users WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| ApiError::not_found("utilisateur introuvable"))?;
    if let Some(r) = &e.role {
        valid_role(r)?;
        if id == me.id && r != "admin" {
            return Err(ApiError::bad("vous ne pouvez pas retirer votre propre rôle admin"));
        }
        st.db().execute("UPDATE users SET role=?1 WHERE id=?2", params![r, id])?;
    }
    if let Some(p) = &e.password {
        validate_password(p)?;
        st.db().execute(
            "UPDATE users SET password_hash=?1 WHERE id=?2",
            params![hash_password(p)?, id],
        )?;
        st.db().execute("DELETE FROM sessions WHERE user_id=?1", [id])?;
        sync_system_user(&st, &username, Some(p)).await;
    }
    if e.reset_2fa == Some(true) {
        st.db().execute("UPDATE users SET totp_enabled=0, totp_secret=NULL WHERE id=?1", [id])?;
    }
    Ok(Json(json!({ "ok": true })))
}

async fn delete_user(AdminUser(me): AdminUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    if id == me.id {
        return Err(ApiError::bad("vous ne pouvez pas supprimer votre propre compte"));
    }
    let username: String = st
        .db()
        .query_row("SELECT username FROM users WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| ApiError::not_found("utilisateur introuvable"))?;
    st.db().execute("DELETE FROM users WHERE id=?1", [id])?;
    delete_system_user(&st, &username).await;
    crate::shares::apply(&st).await.ok();
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/setup/status", get(setup_status))
        .route("/setup", post(do_setup))
        .route("/setup/wizard", post(wizard_done))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/cookie", post(set_cookie))
        .route("/auth/me", get(me))
        .route("/auth/password", post(change_password))
        .route("/auth/prefs", put(set_prefs))
        .route("/auth/desktop", get(get_desktop).put(put_desktop))
        .route("/auth/wallpaper", get(get_wallpaper).post(post_wallpaper).layer(axum::extract::DefaultBodyLimit::max(20 * 1024 * 1024)))
        .route("/auth/2fa/setup", post(totp_setup))
        .route("/auth/2fa/enable", post(totp_enable))
        .route("/auth/2fa/disable", post(totp_disable))
        .route("/users", get(list_users).post(create_user))
        .route("/users/:id", put(edit_user).delete(delete_user))
}
