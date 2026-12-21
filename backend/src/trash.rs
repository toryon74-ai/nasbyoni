//! Corbeille des dossiers partagés : ce qui est supprimé depuis SMB (module « recycle » de Samba)
//! ou depuis l'interface web part dans `<partage>/.corbeille/<utilisateur>/…` et reste récupérable
//! pendant 30 jours (réglable). Vider la corbeille depuis un compte administrateur supprime tout.

use crate::{
    auth::{AdminUser, AuthUser},
    db,
    error::{ApiError, ApiResult},
    shares::Share,
    state::AppState,
};
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const DIR: &str = ".corbeille";
const MAX_ITEMS: usize = 5000;

pub fn days(st: &AppState) -> i64 {
    db::get_setting(&st.db(), "trash_days").and_then(|v| v.parse().ok()).unwrap_or(30).clamp(1, 365)
}

fn canon(p: &str) -> PathBuf {
    let p = PathBuf::from(p);
    p.canonicalize().unwrap_or(p)
}

/// Partage (avec corbeille active) qui contient ce chemin.
fn share_of(st: &AppState, p: &Path) -> Option<(Share, PathBuf)> {
    crate::shares::load(st)
        .into_iter()
        .filter(|s| s.recycle)
        .map(|s| { let r = canon(&s.path); (s, r) })
        .filter(|(_, r)| p.starts_with(r))
        .max_by_key(|(_, r)| r.as_os_str().len())
}

fn user_dir(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_alphanumeric() || "-_.".contains(*c)).collect();
    if n.is_empty() || n.starts_with('.') { "inconnu".into() } else { n }
}

/// Nom libre : « photo.jpg » → « photo (2).jpg » si déjà pris.
fn free_name(p: &Path) -> PathBuf {
    if !p.exists() && p.symlink_metadata().is_err() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 2..10000 {
        let c = p.with_file_name(format!("{stem} ({i}){ext}"));
        if c.symlink_metadata().is_err() {
            return c;
        }
    }
    p.with_file_name(format!("{stem} ({}){ext}", db::now()))
}

/// Met un élément à la corbeille de son partage. Renvoie false s'il n'est dans aucun partage
/// avec corbeille (il sera alors supprimé définitivement).
pub async fn move_to_trash(st: &AppState, user: &str, p: &Path) -> ApiResult<bool> {
    let Some((_, root)) = share_of(st, p) else { return Ok(false) };
    if p == root {
        return Ok(false);
    }
    let rel = p.strip_prefix(&root).map_err(|_| ApiError::bad("chemin invalide"))?.to_path_buf();
    let dest = free_name(&root.join(DIR).join(user_dir(user)).join(&rel));
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let _ = std::process::Command::new("chmod").args(["2775", &root.join(DIR).to_string_lossy()]).status();
    match tokio::fs::rename(p, &dest).await {
        Ok(_) => Ok(true),
        // autre système de fichiers (point de montage dans le partage) : suppression normale
        Err(e) if e.raw_os_error() == Some(18) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Partages dont l'utilisateur peut voir la corbeille, avec le dossier de corbeille visible.
fn visible(st: &AppState, u: &AuthUser) -> Vec<(Share, PathBuf, Option<String>)> {
    crate::shares::load(st)
        .into_iter()
        .filter(|s| s.recycle)
        .filter_map(|s| {
            let root = canon(&s.path);
            if crate::files::authorize(st, u, &root, false).is_err() {
                return None;
            }
            // un compte normal ne voit que ce qu'il a lui-même supprimé
            let only = if u.is_admin() { None } else { Some(user_dir(&u.username)) };
            Some((s, root, only))
        })
        .collect()
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, std::fs::Metadata)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= MAX_ITEMS {
            return;
        }
        let p = e.path();
        let Ok(m) = p.symlink_metadata() else { continue };
        if m.is_dir() {
            walk(base, &p, out);
        } else {
            out.push((p, m));
        }
    }
}

async fn list(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let sets = visible(&st, &u);
    let keep = days(&st);
    let items = tokio::task::spawn_blocking(move || {
        let mut items = vec![];
        for (s, root, only) in sets {
            let tdir = root.join(DIR);
            let Ok(rd) = std::fs::read_dir(&tdir) else { continue };
            for ue in rd.flatten() {
                let user = ue.file_name().to_string_lossy().to_string();
                if only.as_ref().is_some_and(|o| o != &user) || !ue.path().is_dir() {
                    continue;
                }
                let mut files = vec![];
                walk(&ue.path(), &ue.path(), &mut files);
                for (p, m) in files {
                    let rel = p.strip_prefix(ue.path()).unwrap().to_string_lossy().to_string();
                    let deleted = m.ctime();
                    items.push(json!({
                        "share": s.name, "user": user, "rel": rel, "size": m.len(),
                        "deleted_at": deleted, "purge_at": deleted + keep * 86400,
                    }));
                }
            }
        }
        items.sort_by(|a, b| b["deleted_at"].as_i64().cmp(&a["deleted_at"].as_i64()));
        items
    })
    .await
    .unwrap_or_default();
    let truncated = items.len() >= MAX_ITEMS;
    let total: u64 = items.iter().filter_map(|i| i["size"].as_u64()).sum();
    Ok(Json(json!({ "items": items, "total": total, "days": keep, "truncated": truncated, "admin": u.is_admin() })))
}

#[derive(Deserialize)]
struct ItemReq {
    share: String,
    user: String,
    /// chemin dans la corbeille de cet utilisateur (fichier ou dossier)
    rel: String,
}

/// Résout un élément de corbeille en vérifiant les droits.
fn resolve(st: &AppState, u: &AuthUser, r: &ItemReq, write: bool) -> ApiResult<(PathBuf, PathBuf, PathBuf)> {
    let (_, root, only) = visible(st, u)
        .into_iter()
        .find(|(s, _, _)| s.name == r.share)
        .ok_or_else(|| ApiError::forbidden("corbeille inaccessible"))?;
    if only.as_ref().is_some_and(|o| o != &r.user) {
        return Err(ApiError::forbidden("cet élément ne vous appartient pas"));
    }
    if write {
        crate::files::authorize(st, u, &root, true)?;
    }
    let rel = Path::new(&r.rel);
    if r.user.contains('/') || r.user.starts_with('.') || rel.is_absolute()
        || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(ApiError::bad("chemin invalide"));
    }
    let ubase = root.join(DIR).join(&r.user);
    let src = ubase.join(rel);
    let src_c = src.canonicalize().map_err(|_| ApiError::not_found("élément introuvable dans la corbeille"))?;
    if !src_c.starts_with(ubase.canonicalize().unwrap_or(ubase.clone())) {
        return Err(ApiError::forbidden("accès refusé"));
    }
    Ok((root, src_c, rel.to_path_buf()))
}

fn restore_one(src: &Path, dest: &Path) -> std::io::Result<()> {
    if src.is_dir() && !src.is_symlink() {
        std::fs::create_dir_all(dest)?;
        for e in std::fs::read_dir(src)?.flatten() {
            restore_one(&e.path(), &dest.join(e.file_name()))?;
        }
        let _ = std::fs::remove_dir(src);
        return Ok(());
    }
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::rename(src, free_name(dest))
}

async fn restore(u: AuthUser, State(st): State<AppState>, Json(r): Json<ItemReq>) -> ApiResult<Json<Value>> {
    let (root, src, rel) = resolve(&st, &u, &r, true)?;
    let dest = root.join(&rel);
    tokio::task::spawn_blocking(move || restore_one(&src, &dest)).await.map_err(|e| ApiError::bad(e.to_string()))??;
    cleanup_empty(&root.join(DIR));
    Ok(Json(json!({ "ok": true, "path": root.join(rel) })))
}

/// Supprime définitivement un élément (administrateur ou la personne qui l'a supprimé).
async fn remove(u: AuthUser, State(st): State<AppState>, Json(r): Json<ItemReq>) -> ApiResult<Json<Value>> {
    let (root, src, _) = resolve(&st, &u, &r, true)?;
    if src.is_dir() { tokio::fs::remove_dir_all(&src).await?; } else { tokio::fs::remove_file(&src).await?; }
    cleanup_empty(&root.join(DIR));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct EmptyReq {
    share: Option<String>,
}

/// Vider la corbeille : réservé aux administrateurs, supprime vraiment tout.
async fn empty(_a: AdminUser, State(st): State<AppState>, Json(r): Json<EmptyReq>) -> ApiResult<Json<Value>> {
    let mut n = 0;
    for s in crate::shares::load(&st) {
        if r.share.as_ref().is_some_and(|x| x != &s.name) {
            continue;
        }
        let t = canon(&s.path).join(DIR);
        if t.is_dir() {
            tokio::fs::remove_dir_all(&t).await?;
            n += 1;
        }
    }
    Ok(Json(json!({ "ok": true, "emptied": n })))
}

async fn get_config(_a: AdminUser, State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "days": days(&st) }))
}

#[derive(Deserialize)]
struct Cfg {
    days: i64,
}
async fn put_config(_a: AdminUser, State(st): State<AppState>, Json(c): Json<Cfg>) -> ApiResult<Json<Value>> {
    if !(1..=365).contains(&c.days) {
        return Err(ApiError::bad("entre 1 et 365 jours"));
    }
    db::set_setting(&st.db(), "trash_days", &c.days.to_string())?;
    Ok(Json(json!({ "ok": true })))
}

fn cleanup_empty(dir: &Path) {
    fn rec(p: &Path) -> bool {
        let Ok(rd) = std::fs::read_dir(p) else { return false };
        let mut empty = true;
        for e in rd.flatten() {
            let ep = e.path();
            if ep.is_dir() && !ep.is_symlink() {
                if !rec(&ep) || std::fs::remove_dir(&ep).is_err() {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        empty
    }
    rec(dir);
}

/// Purge : ce qui est à la corbeille depuis plus de N jours est supprimé.
pub fn purge(st: &AppState) -> usize {
    let limit = db::now() - days(st) * 86400;
    let mut n = 0;
    for s in crate::shares::load(st) {
        let t = canon(&s.path).join(DIR);
        let mut files = vec![];
        walk(&t, &t, &mut files);
        for (p, m) in files {
            if m.ctime() < limit && std::fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
        cleanup_empty(&t);
    }
    n
}

pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(3600 * 6)).await;
            let s = st.clone();
            let n = tokio::task::spawn_blocking(move || purge(&s)).await.unwrap_or(0);
            if n > 0 {
                tracing::info!("corbeille : {n} fichier(s) de plus de {} jours supprimé(s)", days(&st));
            }
        }
    });
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/trash", get(list))
        .route("/trash/restore", post(restore))
        .route("/trash/delete", post(remove))
        .route("/trash/empty", post(empty))
        .route("/trash/config", get(get_config).put(put_config))
}
