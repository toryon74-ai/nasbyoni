//! Sauvegarde complète du NAS vers un disque cloud (Google Drive, OneDrive, S3…, tout ce que rclone gère).
//!
//! - Configuration : base du NAS (comptes, partages, apps, VM, réglages), fichiers des apps, comptes SMB,
//!   connexions cloud. Archive datée, on garde les N dernières.
//! - Données : dossiers choisis, synchronisés en incrémental. Un fichier modifié ou supprimé n'est pas
//!   perdu : l'ancienne version part dans « versions/<date> » (gardée N jours).
//! - Chiffrement optionnel côté NAS (rclone crypt) : Google ne voit que des fichiers illisibles.
//! - Restauration : dossiers (à leur place ou ailleurs) et configuration complète.

use crate::{
    auth::AdminUser,
    cmd, db,
    error::{ApiError, ApiResult},
    jobs::Jobs,
    state::AppState,
};
use axum::{extract::State, routing::{get, post}, Json, Router};
use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

#[derive(Serialize, Deserialize, Clone)]
pub struct NasBackup {
    pub enabled: bool,
    /// nom du disque cloud (Cloud › Ajouter) : gdrive, onedrive…
    pub remote: String,
    /// dossier de destination sur le cloud
    pub folder: String,
    pub include_config: bool,
    /// dossiers de données à sauvegarder
    pub folders: Vec<String>,
    /// nombre d'archives de configuration gardées
    pub keep_configs: u32,
    /// jours de conservation des anciennes versions de fichiers
    pub keep_versions_days: u32,
    pub encrypt: bool,
    /// heure quotidienne (HH:MM) et jours (0 = lundi … 6 ; vide = tous les jours)
    pub time: String,
    #[serde(default)]
    pub days: Vec<u32>,
    /// limite de débit montant (Mo/s, 0 = illimité)
    #[serde(default)]
    pub bwlimit_mb: u32,
    #[serde(default)]
    pub last_run: Option<i64>,
    #[serde(default)]
    pub last_status: Option<String>,
    #[serde(default)]
    pub last_size: Option<u64>,
}

impl Default for NasBackup {
    fn default() -> Self {
        NasBackup {
            enabled: false, remote: String::new(), folder: "nasbyoni-backup".into(), include_config: true,
            folders: vec!["/DATA/Documents".into(), "/DATA/AppData".into()], keep_configs: 14, keep_versions_days: 30,
            encrypt: false, time: "03:00".into(), days: vec![], bwlimit_mb: 0, last_run: None, last_status: None, last_size: None,
        }
    }
}

fn load(st: &AppState) -> NasBackup {
    db::get_setting(&st.db(), "nasbackup").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save(st: &AppState, c: &NasBackup) -> ApiResult<()> {
    db::set_setting(&st.db(), "nasbackup", &serde_json::to_string(c)?)?;
    Ok(())
}

fn pass_file(st: &AppState) -> PathBuf {
    PathBuf::from(&st.cfg.state_dir).join("nasbackup.key")
}

/// Destination rclone : « gdrive:nasbyoni-backup » ou, chiffré, un « crypt » à la volée par-dessus.
async fn target(st: &AppState, c: &NasBackup) -> anyhow::Result<String> {
    let base = format!("{}:{}", c.remote, c.folder.trim_matches('/'));
    if !c.encrypt {
        return Ok(base);
    }
    let pw = std::fs::read_to_string(pass_file(st)).map_err(|_| anyhow::anyhow!("phrase secrète de chiffrement absente : enregistrez-la dans les réglages"))?;
    let obscured = obscure(pw.trim()).await?;
    Ok(format!(":crypt,remote='{}',password='{}',filename_encryption=standard,directory_name_encryption=true:", base.replace('\'', ""), obscured))
}

async fn obscure(pw: &str) -> anyhow::Result<String> {
    // via l'entrée standard : la phrase n'apparaît pas dans la liste des processus
    let mut ch = tokio::process::Command::new("rclone").args(["obscure", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn()?;
    ch.stdin.take().unwrap().write_all(pw.as_bytes()).await?;
    let o = ch.wait_with_output().await?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if s.is_empty() { anyhow::bail!("rclone obscure a échoué"); }
    Ok(s)
}

fn rc_args(st: &AppState, c: &NasBackup) -> Vec<String> {
    let mut a = vec!["--config".into(), st.cfg.rclone_conf(), "--transfers".into(), "4".into(), "--checkers".into(), "8".into(), "--fast-list".into(), "--stats".into(), "0".into()];
    if c.bwlimit_mb > 0 {
        a.extend(["--bwlimit".into(), format!("{}M", c.bwlimit_mb)]);
    }
    if c.remote_type_is_drive() {
        // Google Drive : pas de fichiers « Google Docs » à convertir, envoi par gros morceaux
        a.extend(["--drive-chunk-size".into(), "64M".into(), "--drive-skip-gdocs".into()]);
    }
    a
}

impl NasBackup {
    fn remote_type_is_drive(&self) -> bool {
        self.remote.to_lowercase().contains("drive") || self.remote.to_lowercase().contains("google")
    }
}

async fn rclone(st: &AppState, c: &NasBackup, args: Vec<String>) -> anyhow::Result<String> {
    let mut a = args;
    a.extend(rc_args(st, c));
    cmd::run_owned("rclone", &a).await
}

/// Archive de la configuration (base SQLite copiée à chaud proprement + fichiers d'état).
async fn config_archive(st: &AppState) -> anyhow::Result<PathBuf> {
    let stamp = Local::now().format("%Y-%m-%d_%H%M").to_string();
    let work = PathBuf::from(&st.cfg.state_dir).join(".nasbackup-work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("state"))?;
    let snap = work.join("state/nasbyoni.db");
    st.db().execute("VACUUM INTO ?1", [snap.to_string_lossy().to_string()])?;
    let tar = work.join(format!("nasbyoni-config-{stamp}.tar.gz"));
    let mut args: Vec<String> = vec!["-czf".into(), tar.to_string_lossy().into(),
        "--exclude=nasbyoni.db".into(), "--exclude=nasbyoni.db-*".into(), "--exclude=thumbs".into(), "--exclude=.nasbackup-work".into(),
        "-C".into(), st.cfg.state_dir.clone(), ".".into(),
        "-C".into(), work.to_string_lossy().into(), "state/nasbyoni.db".into()];
    for extra in ["/etc/nasbyoni", "/var/lib/samba/private", "/etc/samba/smb.conf"] {
        if std::path::Path::new(extra).exists() {
            args.extend(["-C".into(), "/".into(), extra.trim_start_matches('/').into()]);
        }
    }
    let (code, _, err) = cmd::try_run("tar", &args.iter().map(|s| s.as_str()).collect::<Vec<_>>()).await;
    // code 1 = « des fichiers ont changé pendant la lecture » : sans gravité
    if code > 1 {
        anyhow::bail!("archive de configuration : {err}");
    }
    std::fs::set_permissions(&tar, std::fs::Permissions::from_mode(0o600))?;
    Ok(tar)
}

/// data/DATA/Documents : l'arborescence d'origine est gardée telle quelle sur le cloud
fn rel_name(path: &str) -> String {
    path.trim_matches('/').to_string()
}

async fn run(st: &AppState, jobs: &Jobs, jid: &str) -> anyhow::Result<String> {
    let mut c = load(st);
    if c.remote.is_empty() {
        anyhow::bail!("choisissez un disque cloud de destination");
    }
    let dest = target(st, &c).await?;
    let stamp = Local::now().format("%Y-%m-%d_%H%M").to_string();
    let steps = c.folders.len() as f32 + if c.include_config { 1.0 } else { 0.0 } + 1.0;
    let mut done = 0.0;
    let mut report = vec![];
    if c.include_config {
        jobs.progress(jid, 2.0, "archive de la configuration");
        let tar = config_archive(st).await?;
        rclone(st, &c, vec!["copy".into(), tar.to_string_lossy().into(), format!("{dest}/config")]).await?;
        let _ = std::fs::remove_dir_all(tar.parent().unwrap());
        // rotation des archives
        let ls = rclone(st, &c, vec!["lsf".into(), format!("{dest}/config"), "--files-only".into()]).await.unwrap_or_default();
        let mut files: Vec<&str> = ls.lines().filter(|l| l.starts_with("nasbyoni-config-")).collect();
        files.sort();
        let keep = c.keep_configs.max(1) as usize;
        if files.len() > keep {
            for f in &files[..files.len() - keep] {
                let _ = rclone(st, &c, vec!["deletefile".into(), format!("{dest}/config/{f}")]).await;
            }
        }
        report.push("configuration".to_string());
        done += 1.0;
    }
    for f in c.folders.clone() {
        let p = crate::files::check_path(st, &f, true).map_err(|e| anyhow::anyhow!("{f} : {}", e.message))?;
        jobs.progress(jid, done / steps * 100.0, &format!("synchronisation de {f}"));
        let name = rel_name(&p.to_string_lossy());
        rclone(st, &c, vec![
            "sync".into(), p.to_string_lossy().into(), format!("{dest}/data/{name}"),
            "--backup-dir".into(), format!("{dest}/versions/{stamp}/{name}"),
            "--exclude".into(), ".nasbyoni/**".into(), "--exclude".into(), ".system/**".into(), "--exclude".into(), "*.part".into(),
        ]).await.map_err(|e| anyhow::anyhow!("{f} : {e}"))?;
        report.push(f);
        done += 1.0;
    }
    if c.keep_versions_days > 0 {
        jobs.progress(jid, done / steps * 100.0, "nettoyage des anciennes versions");
        let _ = rclone(st, &c, vec!["delete".into(), format!("{dest}/versions"), "--min-age".into(), format!("{}d", c.keep_versions_days), "--rmdirs".into()]).await;
    }
    let size = rclone(st, &c, vec!["size".into(), "--json".into(), dest.clone()]).await.ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["bytes"].as_u64());
    c = load(st);
    c.last_size = size;
    c.last_run = Some(chrono::Utc::now().timestamp());
    c.last_status = Some("ok".into());
    let _ = save(st, &c);
    Ok(format!("Sauvegarde du NAS terminée : {}", report.join(", ")))
}

fn start_job(st: &AppState) -> String {
    let st2 = st.clone();
    st.jobs.spawn("backup", "Sauvegarde complète du NAS vers le cloud", move |jobs, jid| async move {
        let r = run(&st2, &jobs, &jid).await;
        if let Err(e) = &r {
            let mut c = load(&st2);
            c.last_run = Some(chrono::Utc::now().timestamp());
            c.last_status = Some(format!("erreur : {e:#}"));
            let _ = save(&st2, &c);
            crate::notify::send(&st2, crate::notify::Level::Warning, "backup", "Sauvegarde du NAS en échec", &format!("{e:#}"), None, 0);
        }
        r
    })
}

pub fn spawn_scheduler(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let c = load(&st);
            if !c.enabled || c.remote.is_empty() {
                continue;
            }
            let n = Local::now();
            let hm = format!("{:02}:{:02}", n.hour(), n.minute());
            let day_ok = c.days.is_empty() || c.days.contains(&n.weekday().num_days_from_monday());
            let recent = c.last_run.map(|t| chrono::Utc::now().timestamp() - t < 3600).unwrap_or(false);
            let busy = st.jobs.list().iter().any(|j| j.status == "running" && j.title.starts_with("Sauvegarde complète"));
            if hm == c.time && day_ok && !recent && !busy {
                start_job(&st);
            }
        }
    });
}

// ---------------------------------------------------------------- API

async fn get_conf(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    let has_key = pass_file(&st).exists();
    Ok(Json(json!({ "config": c, "has_passphrase": has_key })))
}

#[derive(Deserialize)]
struct PutConf {
    #[serde(flatten)]
    c: NasBackup,
    /// nouvelle phrase secrète (vide = inchangée)
    #[serde(default)]
    passphrase: String,
}

async fn put_conf(_a: AdminUser, State(st): State<AppState>, Json(p): Json<PutConf>) -> ApiResult<Json<Value>> {
    let mut c = p.c;
    let old = load(&st);
    c.last_run = old.last_run;
    c.last_status = old.last_status;
    c.last_size = old.last_size;
    if !c.remote.is_empty() && !c.remote.chars().all(|x| x.is_ascii_alphanumeric() || "-_".contains(x)) {
        return Err(ApiError::bad("disque cloud invalide"));
    }
    if c.folder.contains("..") || c.folder.contains('\'') || c.folder.contains(':') || c.folder.trim_matches('/').is_empty() {
        return Err(ApiError::bad("dossier de destination invalide"));
    }
    if chrono::NaiveTime::parse_from_str(&c.time, "%H:%M").is_err() {
        return Err(ApiError::bad("heure invalide (HH:MM)"));
    }
    for f in &c.folders {
        crate::files::check_path(&st, f, true)?;
    }
    if !p.passphrase.is_empty() {
        if p.passphrase.chars().count() < 10 {
            return Err(ApiError::bad("phrase secrète : 10 caractères minimum"));
        }
        let f = pass_file(&st);
        std::fs::write(&f, p.passphrase.trim())?;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
    }
    if c.encrypt && !pass_file(&st).exists() {
        return Err(ApiError::bad("choisissez une phrase secrète pour le chiffrement (notez-la : sans elle, impossible de restaurer)"));
    }
    if old.encrypt != c.encrypt && old.last_run.is_some() {
        // changer le chiffrement : on repart dans un sous-dossier propre pour ne pas mélanger
        c.folder = format!("{}-{}", c.folder.trim_end_matches('/'), if c.encrypt { "chiffre" } else { "clair" });
    }
    save(&st, &c)?;
    Ok(Json(json!({ "ok": true, "folder": c.folder })))
}

async fn run_now(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    if c.remote.is_empty() {
        return Err(ApiError::bad("choisissez d'abord un disque cloud"));
    }
    Ok(Json(json!({ "job": start_job(&st) })))
}

async fn snapshots(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    if c.remote.is_empty() {
        return Ok(Json(json!({ "configs": [], "folders": [], "versions": [] })));
    }
    let dest = target(&st, &c).await.map_err(|e| ApiError::bad(e.to_string()))?;
    let lsf = |p: String, dirs: bool| {
        let st = st.clone();
        let c = c.clone();
        async move {
            rclone(&st, &c, vec!["lsf".into(), p, if dirs { "--dirs-only".into() } else { "--files-only".into() }]).await.unwrap_or_default()
                .lines().map(|l| l.trim_end_matches('/').to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>()
        }
    };
    let mut configs = lsf(format!("{dest}/config"), false).await;
    configs.sort();
    configs.reverse();
    let folders = c.folders.clone();
    let mut versions = lsf(format!("{dest}/versions"), true).await;
    versions.sort();
    versions.reverse();
    Ok(Json(json!({ "configs": configs, "folders": folders, "versions": versions })))
}

#[derive(Deserialize)]
struct Restore {
    /// folder | config
    kind: String,
    /// dossier sauvegardé (chemin d'origine, ex. /DATA/Documents) ou nom d'archive de configuration
    item: String,
    /// destination (vide = à sa place d'origine). Les fichiers existants plus récents sont gardés.
    #[serde(default)]
    dest: String,
}

async fn restore(_a: AdminUser, State(st): State<AppState>, Json(r): Json<Restore>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    if r.item.contains("..") || r.item.is_empty() || r.item.contains('\'') {
        return Err(ApiError::bad("élément invalide"));
    }
    if r.kind == "config" && (r.item.contains('/') || !r.item.starts_with("nasbyoni-config-")) {
        return Err(ApiError::bad("archive invalide"));
    }
    if r.kind == "folder" && !r.item.starts_with('/') {
        return Err(ApiError::bad("chemin d'origine attendu"));
    }
    let st2 = st.clone();
    let job = st.jobs.spawn("backup", &format!("Restauration de {}", r.item), move |jobs, jid| async move {
        let dest = target(&st2, &c).await?;
        if r.kind == "folder" {
            let to = if r.dest.is_empty() { r.item.clone() } else { r.dest.clone() };
            let to_p = std::path::Path::new(&to);
            if !to_p.exists() { std::fs::create_dir_all(to_p)?; }
            crate::files::check_path(&st2, &to, true).map_err(|e| anyhow::anyhow!(e.message))?;
            jobs.progress(&jid, 10.0, &format!("copie vers {to}"));
            rclone(&st2, &c, vec!["copy".into(), format!("{dest}/data/{}", rel_name(&r.item)), to.clone(), "--update".into()]).await?;
            Ok(format!("Dossier restauré dans {to}"))
        } else {
            let work = PathBuf::from(&st2.cfg.state_dir).join(".restore");
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir_all(&work)?;
            jobs.progress(&jid, 10.0, "téléchargement de l'archive");
            rclone(&st2, &c, vec!["copy".into(), format!("{dest}/config/{}", r.item), work.to_string_lossy().into()]).await?;
            let tar = work.join(&r.item);
            let x = work.join("x");
            std::fs::create_dir_all(&x)?;
            cmd::run("tar", &["-xzf", &tar.to_string_lossy(), "-C", &x.to_string_lossy()]).await?;
            let db = x.join("state/nasbyoni.db");
            if !db.exists() {
                anyhow::bail!("archive invalide (base absente)");
            }
            // appliquée au prochain démarrage du service, avant l'ouverture de la base
            std::fs::copy(&db, PathBuf::from(&st2.cfg.state_dir).join("nasbyoni.db.restore"))?;
            for sub in ["apps", "rclone.conf", "remotes"] {
                let s = x.join(sub);
                if s.exists() {
                    let _ = cmd::run("cp", &["-a", &s.to_string_lossy(), &st2.cfg.state_dir]).await;
                }
            }
            if x.join("var/lib/samba/private").exists() && !st2.cfg.dev_mode {
                let _ = cmd::run("cp", &["-a", &x.join("var/lib/samba/private/.").to_string_lossy(), "/var/lib/samba/private/"]).await;
            }
            let _ = std::fs::remove_dir_all(&work);
            if !st2.cfg.dev_mode {
                tokio::spawn(async {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    let _ = cmd::run("systemctl", &["restart", "nasbyoni-api"]).await;
                });
            }
            Ok("Configuration restaurée : l'interface redémarre, reconnectez-vous dans quelques secondes.".into())
        }
    });
    Ok(Json(json!({ "job": job })))
}

/// À appeler avant d'ouvrir la base : applique une restauration de configuration en attente.
pub fn apply_pending_restore(state_dir: &str) {
    let r = PathBuf::from(state_dir).join("nasbyoni.db.restore");
    if r.exists() {
        let db = PathBuf::from(state_dir).join("nasbyoni.db");
        let _ = std::fs::rename(&db, PathBuf::from(state_dir).join("nasbyoni.db.before-restore"));
        let _ = std::fs::remove_file(PathBuf::from(state_dir).join("nasbyoni.db-wal"));
        let _ = std::fs::remove_file(PathBuf::from(state_dir).join("nasbyoni.db-shm"));
        if std::fs::rename(&r, &db).is_ok() {
            eprintln!("configuration restaurée depuis la sauvegarde");
        }
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/nasbackup", get(get_conf).put(put_conf))
        .route("/nasbackup/run", post(run_now))
        .route("/nasbackup/snapshots", get(snapshots))
        .route("/nasbackup/restore", post(restore))
}
