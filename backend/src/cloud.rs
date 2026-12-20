//! Disques cloud (Google Drive, OneDrive, iCloud Drive, Dropbox, WebDAV, S3…) via rclone.
//! Chaque compte est monté dans /mnt/cloud/<nom> et apparaît dans le gestionnaire de fichiers.
//! La configuration suit le dialogue « question → réponse » non interactif de rclone,
//! ce qui permet de gérer tous les fournisseurs (y compris la 2FA d'iCloud) depuis l'interface.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd::{self, safe_name},
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const PROVIDERS: &[(&str, &str, &str)] = &[
    ("drive", "Google Drive", "oauth"),
    ("onedrive", "Microsoft OneDrive", "oauth"),
    ("iclouddrive", "iCloud Drive", "login"),
    ("dropbox", "Dropbox", "oauth"),
    ("pcloud", "pCloud", "oauth"),
    ("box", "Box", "oauth"),
    ("mega", "MEGA", "login"),
    ("protondrive", "Proton Drive", "login"),
    ("webdav", "WebDAV (Nextcloud, kDrive…)", "login"),
    ("s3", "S3 (AWS, Backblaze, Wasabi, MinIO…)", "keys"),
    ("b2", "Backblaze B2", "keys"),
    ("sftp", "SFTP / serveur SSH", "login"),
    ("ftp", "FTP", "login"),
    ("smb", "Partage SMB (autre NAS)", "login"),
];

fn conf(st: &AppState) -> String {
    st.cfg.rclone_conf()
}

async fn providers(_u: AuthUser) -> Json<Value> {
    Json(json!(PROVIDERS.iter().map(|(id, n, k)| json!({ "id": id, "name": n, "auth": k })).collect::<Vec<_>>()))
}

async fn is_mounted(st: &AppState, name: &str) -> bool {
    cmd::try_run("mountpoint", &["-q", &format!("{}/{}", st.cfg.cloud_root, name)]).await.0 == 0
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("rclone", &["listremotes", "--long", "--config", &conf(&st)]).await.unwrap_or_default();
    let auto: HashMap<String, bool> = {
        let db = st.db();
        let mut s = db.prepare("SELECT name, automount FROM cloud")?;
        let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? == 1)))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut v = vec![];
    for l in out.lines() {
        let Some((n, t)) = l.split_once(':') else { continue };
        let n = n.trim().to_string();
        let t = t.trim().to_string();
        let label = PROVIDERS.iter().find(|p| p.0 == t).map(|p| p.1).unwrap_or(&t);
        v.push(json!({
            "name": n, "type": t, "label": label,
            "mounted": is_mounted(&st, &n).await,
            "automount": auto.get(&n).copied().unwrap_or(true),
            "path": format!("{}/{}", st.cfg.cloud_root, n),
        }));
    }
    Ok(Json(v))
}

/// Normalise la sortie JSON de rclone en { done, state, option, error }
fn rclone_step(out: &str) -> Value {
    let v: Value = serde_json::from_str(out).unwrap_or(json!({}));
    let state = v["State"].as_str().unwrap_or("").to_string();
    let err = v["Error"].as_str().unwrap_or("").to_string();
    let o = &v["Option"];
    json!({
        "done": state.is_empty(),
        "state": state,
        "error": err,
        "option": if o.is_null() { Value::Null } else { json!({
            "name": o["Name"], "help": o["Help"], "default": o["DefaultStr"].as_str().map(Value::from).unwrap_or(o["Default"].clone()),
            "examples": o["Examples"], "is_password": o["IsPassword"], "required": o["Required"],
            "type": o["Type"], "exclusive": o["Exclusive"],
        })},
    })
}

#[derive(Deserialize)]
struct NewRemote {
    name: String,
    provider: String,
    #[serde(default)]
    params: HashMap<String, String>,
}

async fn create(_a: AdminUser, State(st): State<AppState>, Json(r): Json<NewRemote>) -> ApiResult<Json<Value>> {
    let name = safe_name(&r.name)?;
    if !r.provider.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ApiError::bad("fournisseur invalide"));
    }
    let mut args: Vec<String> = vec!["config".into(), "create".into(), name.clone(), r.provider.clone()];
    for (k, v) in &r.params {
        if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(ApiError::bad("paramètre invalide"));
        }
        args.push(format!("{k}={v}"));
    }
    // config_is_local=false : l'autorisation OAuth se fait depuis votre PC (rclone authorize)
    args.extend([
        "config_is_local=false".into(),
        "--non-interactive".into(),
        "--obscure".into(),
        "--config".into(),
        conf(&st),
    ]);
    let out = cmd::run_owned("rclone", &args).await?;
    st.db().execute(
        "INSERT INTO cloud(name,provider,automount) VALUES(?1,?2,1) ON CONFLICT(name) DO UPDATE SET provider=excluded.provider",
        params![name, r.provider],
    )?;
    let step = rclone_step(&out);
    if step["done"] == true {
        let _ = mount_remote(&st, &name).await;
    }
    Ok(Json(step))
}

#[derive(Deserialize)]
struct Continue {
    state: String,
    result: String,
}

async fn cont(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(c): Json<Continue>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let out = cmd::run_owned(
        "rclone",
        &[
            "config".into(), "update".into(), name.clone(), "--continue".into(),
            "--state".into(), c.state, "--result".into(), c.result,
            "--non-interactive".into(), "--obscure".into(), "--config".into(), conf(&st),
        ],
    )
    .await?;
    let step = rclone_step(&out);
    if step["done"] == true {
        let _ = mount_remote(&st, &name).await;
    }
    Ok(Json(step))
}

async fn mount_remote(st: &AppState, name: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(format!("{}/{}", st.cfg.cloud_root, name))?;
    cmd::run("systemctl", &["start", &format!("nasbyoni-cloud@{name}.service")]).await?;
    Ok(())
}

async fn mount(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    mount_remote(&st, &name).await?;
    st.db().execute("UPDATE cloud SET automount=1 WHERE name=?1", [&name])?;
    Ok(Json(json!({ "ok": true })))
}

async fn unmount(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let _ = cmd::run("systemctl", &["stop", &format!("nasbyoni-cloud@{name}.service")]).await;
    st.db().execute("UPDATE cloud SET automount=0 WHERE name=?1", [&name])?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let _ = cmd::run("systemctl", &["stop", &format!("nasbyoni-cloud@{name}.service")]).await;
    let _ = cmd::run("rclone", &["config", "delete", &name, "--config", &conf(&st)]).await;
    st.db().execute("DELETE FROM cloud WHERE name=?1", [&name])?;
    let _ = std::fs::remove_dir(format!("{}/{}", st.cfg.cloud_root, name));
    Ok(Json(json!({ "ok": true })))
}

async fn about(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let out = cmd::run("rclone", &["about", &format!("{name}:"), "--json", "--config", &conf(&st)]).await?;
    Ok(Json(serde_json::from_str(&out).unwrap_or(json!({}))))
}

pub async fn automount(st: &AppState) -> anyhow::Result<()> {
    if st.cfg.dev_mode {
        return Ok(());
    }
    let names: Vec<String> = {
        let db = st.db();
        let mut s = db.prepare("SELECT name FROM cloud WHERE automount=1")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    for n in names {
        if let Err(e) = mount_remote(st, &n).await {
            tracing::warn!("montage cloud {n} : {e:#}");
        }
    }
    Ok(())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/cloud/providers", get(providers))
        .route("/cloud", get(list).post(create))
        .route("/cloud/:name", axum::routing::delete(delete))
        .route("/cloud/:name/continue", post(cont))
        .route("/cloud/:name/mount", post(mount))
        .route("/cloud/:name/unmount", post(unmount))
        .route("/cloud/:name/about", get(about))
}
