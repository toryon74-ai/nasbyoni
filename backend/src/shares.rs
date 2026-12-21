//! Dossiers partagés : SMB (Windows/Mac/Time Machine), NFS, WebDAV, FTP et SFTP.
//! La configuration système est entièrement régénérée depuis la base à chaque modification.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd::{self, safe_name},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, put},
    Json, Router,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const FTP_ROOT: &str = "/srv/nasbyoni-ftp";
const DAV_ROOT: &str = "/srv/nasbyoni-webdav";

#[derive(Serialize, Deserialize, Clone)]
pub struct Share {
    pub name: String,
    pub path: String,
    #[serde(default = "t")]
    pub smb: bool,
    #[serde(default)]
    pub nfs: bool,
    #[serde(default)]
    pub webdav: bool,
    #[serde(default)]
    pub ftp: bool,
    #[serde(default)]
    pub guest: bool,
    #[serde(default)]
    pub timemachine: bool,
    #[serde(default)]
    pub ro_users: Vec<String>,
    #[serde(default)]
    pub rw_users: Vec<String>,
    #[serde(default = "star")]
    pub nfs_clients: String,
    /// corbeille (éléments supprimés récupérables pendant 30 jours)
    #[serde(default = "t")]
    pub recycle: bool,
}
fn t() -> bool { true }
fn star() -> String { "*".into() }

pub fn load(st: &AppState) -> Vec<Share> {
    let db = st.db();
    let tm: Vec<String> = db::get_setting(&db, "timemachine_shares").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let norec: Vec<String> = db::get_setting(&db, "norecycle_shares").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut s = match db.prepare("SELECT name,path,smb,nfs,webdav,ftp,guest,ro_users,rw_users,nfs_clients FROM shares ORDER BY name") {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    s.query_map([], |r| {
        let name: String = r.get(0)?;
        Ok(Share {
            timemachine: tm.contains(&name),
            recycle: !norec.contains(&name),
            name,
            path: r.get(1)?,
            smb: r.get::<_, i64>(2)? == 1,
            nfs: r.get::<_, i64>(3)? == 1,
            webdav: r.get::<_, i64>(4)? == 1,
            ftp: r.get::<_, i64>(5)? == 1,
            guest: r.get::<_, i64>(6)? == 1,
            ro_users: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
            rw_users: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
            nfs_clients: r.get(9)?,
        })
    })
    .map(|it| it.filter_map(|x| x.ok()).collect())
    .unwrap_or_default()
}

fn save(st: &AppState, s: &Share) -> ApiResult<()> {
    let db = st.db();
    db.execute(
        "INSERT INTO shares(name,path,smb,nfs,webdav,ftp,guest,ro_users,rw_users,nfs_clients) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
         ON CONFLICT(name) DO UPDATE SET path=excluded.path, smb=excluded.smb, nfs=excluded.nfs, webdav=excluded.webdav,
         ftp=excluded.ftp, guest=excluded.guest, ro_users=excluded.ro_users, rw_users=excluded.rw_users, nfs_clients=excluded.nfs_clients",
        params![
            s.name, s.path, s.smb as i64, s.nfs as i64, s.webdav as i64, s.ftp as i64, s.guest as i64,
            serde_json::to_string(&s.ro_users)?, serde_json::to_string(&s.rw_users)?, s.nfs_clients
        ],
    )?;
    let mut tm: Vec<String> = db::get_setting(&db, "timemachine_shares").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    tm.retain(|n| n != &s.name);
    if s.timemachine { tm.push(s.name.clone()); }
    db::set_setting(&db, "timemachine_shares", &serde_json::to_string(&tm)?)?;
    let mut nr: Vec<String> = db::get_setting(&db, "norecycle_shares").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    nr.retain(|n| n != &s.name);
    if !s.recycle { nr.push(s.name.clone()); }
    db::set_setting(&db, "norecycle_shares", &serde_json::to_string(&nr)?)?;
    Ok(())
}

fn users(st: &AppState) -> Vec<String> {
    let db = st.db();
    let mut s = match db.prepare("SELECT username FROM users") { Ok(s) => s, Err(_) => return vec![] };
    s.query_map([], |r| r.get::<_, String>(0)).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
}

fn smb_conf(st: &AppState, shares: &[Share]) -> String {
    let host = db::get_setting(&st.db(), "hostname").unwrap_or_else(|| "nasbyoni".into());
    let mut c = format!(
        r#"# Généré par nasbyoni — ne pas modifier à la main
[global]
   workgroup = WORKGROUP
   server string = nasbyoni
   netbios name = {host}
   security = user
   map to guest = Bad User
   guest account = nobody
   server min protocol = SMB2_10
   smb encrypt = if_required
   vfs objects = catia fruit streams_xattr
   fruit:metadata = stream
   fruit:model = MacSamba
   fruit:posix_rename = yes
   fruit:veto_appledouble = no
   fruit:nfs_aces = no
   fruit:wipe_intentionally_left_blank_rfork = yes
   fruit:delete_empty_adfiles = yes
   log file = /var/log/samba/log.%m
   max log size = 1000
   logging = file
   load printers = no
   printing = bsd
   printcap name = /dev/null
   disable spoolss = yes
   unix extensions = no
"#
    );
    for s in shares.iter().filter(|s| s.smb) {
        c += &format!("\n[{}]\n   path = {}\n   browseable = yes\n   create mask = 0664\n   directory mask = 2775\n   force group = nasbyoni\n", s.name, s.path);
        if s.guest {
            c += "   guest ok = yes\n   read only = no\n   force user = nobody\n";
        } else if s.ro_users.is_empty() && s.rw_users.is_empty() {
            c += "   valid users = @nasbyoni\n   read only = no\n";
        } else {
            let mut all: Vec<String> = s.ro_users.iter().chain(s.rw_users.iter()).cloned().collect();
            all.sort();
            all.dedup();
            c += &format!("   valid users = {}\n   read only = yes\n   write list = {}\n", all.join(" "), s.rw_users.join(" "));
        }
        if s.timemachine {
            c += "   fruit:time machine = yes\n   fruit:time machine max size = 0\n";
        }
        if s.recycle && !s.timemachine {
            c += "   vfs objects = catia fruit streams_xattr recycle\n   recycle:repository = .corbeille/%U\n   recycle:keeptree = yes\n   recycle:versions = yes\n   recycle:touch = no\n   recycle:directory_mode = 2775\n   recycle:exclude = *.tmp,~$*,.~lock*,*.part\n   recycle:exclude_dir = .corbeille\n   veto files = /.corbeille/\n";
        }
    }
    c
}

pub async fn set_webdav_password(st: &AppState, user: &str, pw: &str) {
    let f = format!("{}/webdav.htpasswd", st.cfg.state_dir);
    let mut args = vec!["-B", "-b"];
    if !std::path::Path::new(&f).exists() { args.push("-c"); }
    args.push(&f);
    args.push(user);
    args.push(pw);
    let _ = cmd::run("htpasswd", &args).await;
}

pub async fn remove_webdav_user(st: &AppState, user: &str) {
    let f = format!("{}/webdav.htpasswd", st.cfg.state_dir);
    let _ = cmd::run("htpasswd", &["-D", &f, user]).await;
}

/// Régénère toute la configuration des partages et relance les services concernés.
pub async fn apply(st: &AppState) -> anyhow::Result<()> {
    if st.cfg.dev_mode {
        return Ok(());
    }
    let shares = load(st);
    let _ = users(st);

    // droits de base des dossiers partagés
    for s in &shares {
        let _ = std::fs::create_dir_all(&s.path);
        let _ = cmd::run("chgrp", &["nasbyoni", &s.path]).await;
        let _ = cmd::run("chmod", &["2775", &s.path]).await;
    }

    // --- SMB
    std::fs::write("/etc/samba/smb.conf", smb_conf(st, &shares))?;
    let any_smb = shares.iter().any(|s| s.smb);
    if any_smb {
        // un par un : un service absent (wsdd n'existe plus sous Debian 13) ne doit pas bloquer les autres
        for unit in ["smbd", "nmbd", "wsdd2", "wsdd"] {
            if std::path::Path::new(&format!("/lib/systemd/system/{unit}.service")).exists()
                || std::path::Path::new(&format!("/usr/lib/systemd/system/{unit}.service")).exists()
            {
                let _ = cmd::run("systemctl", &["enable", "--now", unit]).await;
            }
        }
        let _ = cmd::run("smbcontrol", &["all", "reload-config"]).await;
    }
    // Annonce Time Machine / SMB via Avahi
    let tm: Vec<&Share> = shares.iter().filter(|s| s.timemachine && s.smb).collect();
    let mut avahi = String::from("<?xml version=\"1.0\" standalone='no'?>\n<!DOCTYPE service-group SYSTEM \"avahi-service.dtd\">\n<service-group>\n  <name replace-wildcards=\"yes\">%h</name>\n  <service><type>_smb._tcp</type><port>445</port></service>\n  <service><type>_device-info._tcp</type><port>0</port><txt-record>model=TimeCapsule8,119</txt-record></service>\n");
    if !tm.is_empty() {
        avahi += "  <service><type>_adisk._tcp</type><port>9</port>\n    <txt-record>sys=waMa=0,adVF=0x100</txt-record>\n";
        for (i, s) in tm.iter().enumerate() {
            avahi += &format!("    <txt-record>dk{i}=adVN={},adVF=0x82</txt-record>\n", s.name);
        }
        avahi += "  </service>\n";
    }
    avahi += "  <service><type>_http._tcp</type><port>80</port></service>\n</service-group>\n";
    let _ = std::fs::write("/etc/avahi/services/nasbyoni.service", avahi);

    // --- NFS
    let gid = cmd::run("getent", &["group", "nasbyoni"]).await.ok()
        .and_then(|l| l.split(':').nth(2).map(|g| g.trim().to_string())).unwrap_or_else(|| "100".into());
    let mut exports = String::from("# Généré par nasbyoni\n");
    for s in shares.iter().filter(|s| s.nfs) {
        for client in s.nfs_clients.split([',', ' ']).filter(|c| !c.is_empty()) {
            let safe = client.chars().all(|c| c.is_ascii_alphanumeric() || "./*-:".contains(c));
            if safe {
                exports += &format!("\"{}\" {client}(rw,sync,no_subtree_check,all_squash,anonuid=65534,anongid={gid})\n", s.path);
            }
        }
    }
    let _ = std::fs::create_dir_all("/etc/exports.d");
    std::fs::write("/etc/exports.d/nasbyoni.exports", exports)?;
    if shares.iter().any(|s| s.nfs) {
        let _ = cmd::run("systemctl", &["enable", "--now", "nfs-server"]).await;
        let _ = cmd::run("exportfs", &["-ra"]).await;
    } else {
        let _ = cmd::run("exportfs", &["-ra"]).await;
    }

    // --- WebDAV (rclone serve webdav, port 5005) : liens vers les dossiers partagés
    let _ = std::fs::remove_dir_all(DAV_ROOT);
    std::fs::create_dir_all(DAV_ROOT)?;
    for s in shares.iter().filter(|s| s.webdav) {
        let _ = std::os::unix::fs::symlink(&s.path, format!("{DAV_ROOT}/{}", s.name));
    }
    if shares.iter().any(|s| s.webdav) {
        let _ = cmd::run("systemctl", &["enable", "nasbyoni-webdav"]).await;
        let _ = cmd::run("systemctl", &["restart", "nasbyoni-webdav"]).await;
    } else {
        let _ = cmd::run("systemctl", &["disable", "--now", "nasbyoni-webdav"]).await;
    }

    // --- FTP + SFTP : racine chroot avec des montages « bind » des partages
    std::fs::create_dir_all(FTP_ROOT)?;
    if let Ok(rd) = std::fs::read_dir(FTP_ROOT) {
        for e in rd.flatten() {
            let p = e.path().to_string_lossy().to_string();
            let _ = cmd::run("umount", &["-l", &p]).await;
            let _ = std::fs::remove_dir(&p);
        }
    }
    for s in shares.iter().filter(|s| s.ftp) {
        let target = format!("{FTP_ROOT}/{}", s.name);
        std::fs::create_dir_all(&target)?;
        let _ = cmd::run("mount", &["--bind", &s.path, &target]).await;
    }
    if shares.iter().any(|s| s.ftp) {
        let _ = cmd::run("systemctl", &["enable", "--now", "vsftpd"]).await;
        let _ = cmd::run("systemctl", &["restart", "vsftpd"]).await;
    }
    // les ports ouverts suivent les partages activés
    if let Err(e) = crate::firewall::apply(st).await {
        tracing::error!("pare-feu : {e:#}");
    }
    Ok(())
}

async fn list(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let host = db::get_setting(&st.db(), "hostname").unwrap_or_else(|| "nasbyoni".into());
    let ips = crate::network::primary_ips().await;
    let ip = ips.first().cloned().unwrap_or_else(|| format!("{host}.local"));
    let shares: Vec<Value> = load(&st).into_iter().map(|s| {
        let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
        v["urls"] = json!({
            "smb_windows": format!("\\\\{ip}\\{}", s.name),
            "smb_mac": format!("smb://{ip}/{}", s.name),
            "nfs": format!("{ip}:{}", s.path),
            "webdav": format!("http://{ip}:5005/{}", s.name),
            "ftp": format!("ftp://{ip}/{}", s.name),
            "sftp": format!("sftp://{ip}/{}", s.name),
        });
        v
    }).collect();
    Ok(Json(json!({ "shares": shares, "users": users(&st) })))
}

async fn upsert(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(mut s): Json<Share>) -> ApiResult<Json<Value>> {
    s.name = safe_name(&name)?;
    let p = crate::files::check_path(&st, &s.path, false)?;
    std::fs::create_dir_all(&p)?;
    s.path = p.to_string_lossy().to_string();
    let known = users(&st);
    for u in s.ro_users.iter().chain(s.rw_users.iter()) {
        if !known.contains(u) {
            return Err(ApiError::bad(format!("utilisateur inconnu : {u}")));
        }
    }
    save(&st, &s)?;
    apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    st.db().execute("DELETE FROM shares WHERE name=?1", [&name])?;
    apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/shares", get(list))
        .route("/shares/:name", put(upsert).delete(remove))
}
