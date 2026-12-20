//! Dossiers d'autres NAS / PC (SMB et NFS), montés dans /mnt/remote/<nom> comme sur ZimaOS.
//! Ils apparaissent dans Fichiers, peuvent servir de destination de sauvegarde, être lus et écrits.
//! Les mots de passe sont dans un fichier 0600 lu par mount.cifs : jamais dans la ligne de commande.

use crate::{
    auth::AdminUser,
    cmd, db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{delete, get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path as FsPath, PathBuf};

#[derive(Serialize, Deserialize, Clone)]
pub struct Remote {
    pub name: String,
    /// smb | nfs
    pub kind: String,
    pub host: String,
    /// SMB : nom du partage ; NFS : chemin exporté (/volume1/backup)
    pub share: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    /// version SMB (auto, 3.1.1, 3.0, 2.1, 1.0)
    #[serde(default = "auto")]
    pub version: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default = "yes")]
    pub automount: bool,
}
fn auto() -> String { "auto".into() }
fn yes() -> bool { true }

pub fn load(st: &AppState) -> Vec<Remote> {
    db::get_setting(&st.db(), "remotes").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(st: &AppState, v: &[Remote]) -> ApiResult<()> {
    db::set_setting(&st.db(), "remotes", &serde_json::to_string(v)?)?;
    Ok(())
}

fn cred_file(st: &AppState, name: &str) -> PathBuf {
    PathBuf::from(&st.cfg.state_dir).join("remotes").join(format!("{name}.cred"))
}

pub fn is_mounted(p: &FsPath) -> bool {
    let s = p.to_string_lossy();
    std::fs::read_to_string("/proc/mounts").unwrap_or_default().lines().any(|l| l.split_whitespace().nth(1) == Some(&s))
}

fn valid_host(h: &str) -> bool {
    !h.is_empty() && h.len() < 254 && !h.starts_with('-') && h.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
}
fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}
fn valid_share(kind: &str, s: &str) -> bool {
    if s.is_empty() || s.len() > 200 || s.contains("..") || s.contains(',') || s.contains('\n') || s.starts_with('-') {
        return false;
    }
    if kind == "nfs" { s.starts_with('/') } else { !s.contains('/') && !s.contains('\\') }
}

async fn mount_one(st: &AppState, r: &Remote) -> anyhow::Result<()> {
    let target = PathBuf::from(&st.cfg.remote_root).join(&r.name);
    if is_mounted(&target) {
        return Ok(());
    }
    std::fs::create_dir_all(&target)?;
    let t = target.to_string_lossy().to_string();
    let ro = if r.read_only { "ro" } else { "rw" };
    let (src, fstype, opts) = if r.kind == "nfs" {
        (format!("{}:{}", r.host, r.share), "nfs", format!("{ro},soft,timeo=150,retrans=3,_netdev,nofail"))
    } else {
        let cred = cred_file(st, &r.name);
        let mut o = format!("{ro},credentials={},uid=0,gid=100,file_mode=0664,dir_mode=0775,iocharset=utf8,_netdev,nofail,noserverino", cred.display());
        if r.version != "auto" && !r.version.is_empty() {
            o.push_str(&format!(",vers={}", r.version));
        }
        (format!("//{}/{}", r.host, r.share), "cifs", o)
    };
    let (code, _, err) = cmd::try_run("timeout", &["25", "mount", "-t", fstype, &src, &t, "-o", &opts]).await;
    if code != 0 {
        let msg = err.trim();
        let hint = if msg.contains("13") || msg.contains("Permission denied") { " — identifiant ou mot de passe refusé" }
            else if msg.contains("112") || msg.contains("Host is down") || code == 124 { " — machine injoignable (allumée ? même réseau ?)" }
            else if msg.contains("No such") || msg.contains("2)") { " — partage introuvable sur cette machine" }
            else if msg.contains("95") || msg.contains("Operation not supported") { " — essayez une autre version SMB (ex. 2.1 ou 1.0 pour un vieux NAS)" }
            else { "" };
        anyhow::bail!("montage impossible : {msg}{hint}");
    }
    Ok(())
}

async fn unmount_one(st: &AppState, name: &str) {
    let target = PathBuf::from(&st.cfg.remote_root).join(name);
    if is_mounted(&target) {
        let t = target.to_string_lossy().to_string();
        if cmd::try_run("umount", &[&t]).await.0 != 0 {
            let _ = cmd::try_run("umount", &["-l", &t]).await;
        }
    }
    let _ = std::fs::remove_dir(&target);
}

/// Au démarrage : on monte en arrière-plan pour ne pas bloquer si un NAS distant est éteint.
pub async fn mount_all(st: &AppState) {
    if st.cfg.dev_mode {
        return;
    }
    for r in load(st).into_iter().filter(|r| r.automount) {
        let st = st.clone();
        tokio::spawn(async move {
            if let Err(e) = mount_one(&st, &r).await {
                tracing::warn!("dossier distant {} : {e:#}", r.name);
            }
        });
    }
}

// ---------------------------------------------------------------- API

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mut out = vec![];
    for r in load(&st) {
        let path = PathBuf::from(&st.cfg.remote_root).join(&r.name);
        let mounted = is_mounted(&path);
        let (mut size, mut used) = (0u64, 0u64);
        if mounted {
            let df = cmd::run("df", &["-B1", "--output=size,used", &path.to_string_lossy()]).await.unwrap_or_default();
            if let Some(l) = df.lines().nth(1) {
                let c: Vec<u64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if c.len() == 2 { size = c[0]; used = c[1]; }
            }
        }
        out.push(json!({ "remote": r, "path": path, "mounted": mounted, "size": size, "used": used }));
    }
    Ok(Json(json!(out)))
}

#[derive(Deserialize)]
struct AddReq {
    #[serde(flatten)]
    r: Remote,
    #[serde(default)]
    password: String,
}

async fn add(_a: AdminUser, State(st): State<AppState>, Json(a): Json<AddReq>) -> ApiResult<Json<Value>> {
    let mut r = a.r;
    r.name = r.name.trim().to_string();
    r.host = r.host.trim().trim_start_matches("smb://").trim_start_matches("\\\\").trim_end_matches('/').to_string();
    r.share = r.share.trim().trim_matches(|c| r.kind == "smb" && c == '/').to_string();
    if !valid_name(&r.name) {
        return Err(ApiError::bad("nom invalide (lettres, chiffres, - et _)"));
    }
    if r.kind != "smb" && r.kind != "nfs" {
        return Err(ApiError::bad("type inconnu"));
    }
    if !valid_host(&r.host) || !valid_share(&r.kind, &r.share) {
        return Err(ApiError::bad("adresse ou partage invalide"));
    }
    if !["auto", "3.1.1", "3.0", "2.1", "2.0", "1.0"].contains(&r.version.as_str()) {
        return Err(ApiError::bad("version SMB invalide"));
    }
    for f in [&r.username, &r.domain, &a.password] {
        if f.contains('\n') || f.contains('\r') {
            return Err(ApiError::bad("caractère interdit"));
        }
    }
    let mut all = load(&st);
    let existing = all.iter().position(|x| x.name == r.name);
    if r.kind == "smb" {
        let f = cred_file(&st, &r.name);
        std::fs::create_dir_all(f.parent().unwrap())?;
        // en modification sans nouveau mot de passe, on garde l'ancien
        let keep = existing.is_some() && a.password.is_empty() && f.exists();
        if !keep {
            let body = if r.username.is_empty() {
                "username=guest\npassword=\n".to_string()
            } else {
                format!("username={}\npassword={}\n{}", r.username, a.password, if r.domain.is_empty() { String::new() } else { format!("domain={}\n", r.domain) })
            };
            std::fs::write(&f, body)?;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    if existing.is_some() {
        unmount_one(&st, &r.name).await;
    }
    if !st.cfg.dev_mode {
        mount_one(&st, &r).await.map_err(|e| ApiError::bad(e.to_string()))?;
    }
    match existing {
        Some(i) => all[i] = r,
        None => all.push(r),
    }
    save(&st, &all)?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let mut all = load(&st);
    let before = all.len();
    all.retain(|r| r.name != name);
    if all.len() == before {
        return Err(ApiError::not_found("dossier distant introuvable"));
    }
    unmount_one(&st, &name).await;
    let _ = std::fs::remove_file(cred_file(&st, &name));
    save(&st, &all)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Act {
    action: String,
}

async fn action(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(a): Json<Act>) -> ApiResult<Json<Value>> {
    let r = load(&st).into_iter().find(|r| r.name == name).ok_or_else(|| ApiError::not_found("dossier distant introuvable"))?;
    match a.action.as_str() {
        "mount" => mount_one(&st, &r).await.map_err(|e| ApiError::bad(e.to_string()))?,
        "unmount" => unmount_one(&st, &name).await,
        _ => return Err(ApiError::bad("action inconnue")),
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Discover {
    #[serde(default)]
    host: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
}

/// Sans hôte : machines annoncées sur le réseau (mDNS/Bonjour + NetBIOS).
/// Avec un hôte : liste de ses partages SMB et exports NFS.
async fn discover(_a: AdminUser, State(st): State<AppState>, Json(d): Json<Discover>) -> ApiResult<Json<Value>> {
    if st.cfg.dev_mode {
        return Ok(Json(if d.host.is_empty() {
            json!({ "hosts": [{ "name": "NAS-Salon", "host": "192.168.1.30", "smb": true, "nfs": false }] })
        } else {
            json!({ "smb": ["Public", "Backup", "Photos"], "nfs": [], "error": null })
        }));
    }
    if d.host.is_empty() {
        let mut hosts: Vec<Value> = vec![];
        let out = cmd::run("timeout", &["6", "avahi-browse", "-tpr", "_smb._tcp"]).await.unwrap_or_default();
        let out2 = cmd::run("timeout", &["6", "avahi-browse", "-tpr", "_nfs._tcp"]).await.unwrap_or_default();
        for (o, kind) in [(out, "smb"), (out2, "nfs")] {
            for l in o.lines().filter(|l| l.starts_with('=')) {
                let c: Vec<&str> = l.split(';').collect();
                if c.len() < 8 || c[2] != "IPv4" {
                    continue;
                }
                let (name, ip) = (c[3].replace("\\032", " "), c[7].to_string());
                if let Some(h) = hosts.iter_mut().find(|h| h["host"] == ip) {
                    h[kind] = json!(true);
                } else {
                    hosts.push(json!({ "name": name, "host": ip, "smb": kind == "smb", "nfs": kind == "nfs" }));
                }
            }
        }
        return Ok(Json(json!({ "hosts": hosts })));
    }
    if !valid_host(&d.host) {
        return Err(ApiError::bad("adresse invalide"));
    }
    // identifiants passés par un fichier temporaire 0600 (jamais dans la ligne de commande)
    let tmp = PathBuf::from(&st.cfg.state_dir).join(format!("remotes/.probe-{}", std::process::id()));
    std::fs::create_dir_all(tmp.parent().unwrap())?;
    let auth = if d.username.is_empty() { "username=guest\npassword=\n".to_string() } else { format!("username={}\npassword={}\n", d.username.replace('\n', ""), d.password.replace('\n', "")) };
    std::fs::write(&tmp, auth)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    let (code, out, err) = cmd::try_run("timeout", &["12", "smbclient", "-g", "-L", &d.host, "-A", &tmp.to_string_lossy()]).await;
    let _ = std::fs::remove_file(&tmp);
    let smb: Vec<String> = out.lines().filter_map(|l| l.strip_prefix("Disk|")).map(|l| l.split('|').next().unwrap_or("").to_string()).filter(|s| !s.ends_with('$')).collect();
    let nfs_out = cmd::run("timeout", &["8", "showmount", "-e", "--no-headers", &d.host]).await.unwrap_or_default();
    let nfs: Vec<String> = nfs_out.lines().filter_map(|l| l.split_whitespace().next()).map(String::from).collect();
    let error = if smb.is_empty() && nfs.is_empty() {
        Some(if err.contains("LOGON_FAILURE") || err.contains("ACCESS_DENIED") { "identifiants refusés".to_string() } else if code == 124 { "pas de réponse".into() } else { err.lines().last().unwrap_or("aucun partage trouvé").to_string() })
    } else { None };
    Ok(Json(json!({ "smb": smb, "nfs": nfs, "error": error })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/remotes", get(list).post(add))
        .route("/remotes/discover", post(discover))
        .route("/remotes/:name", delete(remove).post(action))
}
