//! Gestionnaire d'ISO : liste, envoi depuis le PC, téléchargement depuis une URL, suppression.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Multipart, Path, State},
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};

const EXTS: &[&str] = &["iso", "img", "qcow2", "vdi", "vmdk", "vhd", "vhdx", "ova", "raw"];

pub fn check_iso_path(st: &AppState, p: &str) -> ApiResult<PathBuf> {
    let pb = crate::files::check_path(st, p, true)?;
    if !pb.is_file() {
        return Err(ApiError::bad("fichier ISO introuvable"));
    }
    Ok(pb)
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    let mut v = vec![];
    let mut rd = tokio::fs::read_dir(&st.cfg.iso_dir).await?;
    while let Some(e) = rd.next_entry().await? {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let ext = FsPath::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !EXTS.contains(&ext.as_str()) {
            continue;
        }
        let md = e.metadata().await?;
        let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        v.push(json!({ "name": name, "path": e.path(), "size": md.len(), "mtime": mtime, "ext": ext }));
    }
    v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(v))
}

async fn upload(_a: AdminUser, State(st): State<AppState>, mp: Multipart) -> ApiResult<Json<Value>> {
    let dir = PathBuf::from(&st.cfg.iso_dir);
    let saved = crate::files::stream_upload(&dir, mp).await?;
    Ok(Json(json!({ "saved": saved })))
}

#[derive(Deserialize)]
struct Dl {
    url: String,
    name: Option<String>,
}

async fn download(_a: AdminUser, State(st): State<AppState>, Json(d): Json<Dl>) -> ApiResult<Json<Value>> {
    if !(d.url.starts_with("https://") || d.url.starts_with("http://")) {
        return Err(ApiError::bad("URL http(s) attendue"));
    }
    let guessed = d.url.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("image.iso").to_string();
    let name = d.name.filter(|n| !n.is_empty()).unwrap_or(guessed);
    let name = FsPath::new(&name).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.is_empty() || name.starts_with('.') {
        return Err(ApiError::bad("nom de fichier invalide"));
    }
    let dest = format!("{}/{}", st.cfg.iso_dir, name);
    let part = format!("{}/.{}.part", st.cfg.iso_dir, name);
    let url = d.url.clone();
    let job = st.jobs.spawn("iso", &format!("Téléchargement de {name}"), move |jobs, jid| async move {
        // taille totale (si le serveur la donne)
        let head = cmd::run("curl", &["-sIL", "--max-time", "20", &url]).await.unwrap_or_default();
        let total: u64 = head
            .lines()
            .filter(|l| l.to_lowercase().starts_with("content-length:"))
            .last()
            .and_then(|l| l.split(':').nth(1))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let mut child = tokio::process::Command::new("curl")
            .args(["-fL", "--retry", "3", "-s", "-o", &part, &url])
            .spawn()?;
        loop {
            tokio::select! {
                r = child.wait() => {
                    let s = r?;
                    if !s.success() {
                        let _ = std::fs::remove_file(&part);
                        anyhow::bail!("téléchargement échoué");
                    }
                    break;
                }
                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                    let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                    let pct = if total > 0 { got as f32 / total as f32 * 100.0 } else { -1.0 };
                    jobs.progress(&jid, pct, &format!("{:.0} Mo{}", got as f64 / 1e6, if total > 0 { format!(" / {:.0} Mo", total as f64 / 1e6) } else { String::new() }));
                }
            }
        }
        std::fs::rename(&part, &dest)?;
        Ok(format!("{dest} prêt"))
    });
    Ok(Json(json!({ "job": job })))
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let p = check_iso_path(&st, &format!("{}/{}", st.cfg.iso_dir, name))?;
    if !p.starts_with(&st.cfg.iso_dir) {
        return Err(ApiError::forbidden("hors du dossier ISO"));
    }
    tokio::fs::remove_file(&p).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn suggestions(_u: AuthUser) -> Json<Value> {
    Json(json!([
        { "name": "Pilotes VirtIO pour Windows (virtio-win.iso)", "url": "https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/stable-virtio/virtio-win.iso", "note": "indispensable pour installer Windows avec des disques/cartes VirtIO" },
        { "name": "Debian (page officielle)", "page": "https://www.debian.org/distrib/netinst" },
        { "name": "Ubuntu Server", "page": "https://ubuntu.com/download/server" },
        { "name": "Linux Mint", "page": "https://www.linuxmint.com/download.php" },
        { "name": "Windows 11", "page": "https://www.microsoft.com/software-download/windows11" },
        { "name": "Windows 10", "page": "https://www.microsoft.com/software-download/windows10ISO" },
        { "name": "TrueNAS / OPNsense / pfSense…", "page": "https://www.opnsense.org/download/" }
    ]))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/isos", get(list))
        .route("/isos/upload", post(upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/isos/download", post(download))
        .route("/isos/suggestions", get(suggestions))
        .route("/isos/:name", delete(remove))
}
