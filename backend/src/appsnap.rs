//! Sauvegardes et versions des applications.
//! - « Sauvegarder maintenant » : configuration + images + données (AppData), gardée jusqu'à suppression.
//! - Une version est prise automatiquement à chaque modification faite par l'utilisateur
//!   (réglages, compose, mise à jour) et gardée 30 jours. Rien n'est pris pour ce que l'appli
//!   fait toute seule.
//! - Mise à jour automatique (interrupteur par appli, la nuit) : version, pull, redémarrage,
//!   vérification, retour arrière automatique si l'appli ne démarre pas.

use crate::{
    auth::AdminUser,
    cmd::{self, safe_name},
    db,
    docker::{app_compose, app_dir, compose, json_lines},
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
use std::collections::BTreeMap;
use std::path::PathBuf;

const KEEP_DAYS: i64 = 30;
/// au-delà, les versions automatiques ne copient pas les données (seulement la configuration)
const AUTO_DATA_MAX: u64 = 512 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct SnapMeta {
    pub id: String,
    pub app: String,
    pub at: i64,
    /// manual (gardée) · change (modif, 30 j) · update (avant mise à jour, 30 j)
    pub kind: String,
    pub reason: String,
    pub with_data: bool,
    pub data_size: u64,
    /// service → image (référence d'origine, étiquette de sauvegarde)
    pub images: BTreeMap<String, (String, String)>,
    pub title: String,
    pub icon: Option<String>,
    pub port: Option<String>,
    pub scheme: Option<String>,
    pub index_path: Option<String>,
    pub source: Option<String>,
}

fn root(st: &AppState, app: &str) -> PathBuf {
    PathBuf::from(format!("{}/.nasbyoni/app-snapshots/{app}", st.cfg.data_root))
}

pub fn list(st: &AppState, app: &str) -> Vec<SnapMeta> {
    let mut v: Vec<SnapMeta> = std::fs::read_dir(root(st, app))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("meta.json")).ok())
        .filter_map(|s| serde_json::from_str(&s).ok())
        .collect();
    v.sort_by(|a, b| b.at.cmp(&a.at));
    v
}

fn du(p: &std::path::Path) -> u64 {
    std::process::Command::new("du").args(["-sb", &p.to_string_lossy()]).output().ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().and_then(|x| x.parse().ok()))
        .unwrap_or(0)
}

async fn containers_of(st: &AppState, app: &str) -> Vec<Value> {
    let f = app_compose(st, app);
    let out = compose(&["-p", app, "-f", &f, "ps", "-a", "--format", "json"]).await.unwrap_or_default();
    serde_json::from_str::<Vec<Value>>(&out).unwrap_or_else(|_| json_lines(&out))
}

/// Crée une version. `data` : None = automatique (données si petites), Some(b) = forcé.
pub async fn take(st: &AppState, app: &str, kind: &str, reason: &str, data: Option<bool>) -> anyhow::Result<SnapMeta> {
    let app = safe_name(app)?;
    let compose_file = app_compose(st, &app);
    if !std::path::Path::new(&compose_file).exists() {
        anyhow::bail!("application introuvable");
    }
    let at = db::now();
    let sid = format!("{at}-{kind}");
    let dir = root(st, &app).join(&sid);
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(&compose_file, dir.join("docker-compose.yml"))?;
    let _ = std::fs::copy(format!("{}/.env", app_dir(st, &app)), dir.join("env"));
    let row: Option<(String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> = st.db()
        .query_row("SELECT title,icon,port,scheme,index_path,source FROM apps WHERE id=?1", [&app], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        }).ok();
    let (title, icon, port, scheme, index_path, source) = row.unwrap_or((app.clone(), None, None, None, None, None));

    // images actuelles : étiquetées pour qu'un nettoyage Docker ne les efface pas
    let mut images = BTreeMap::new();
    for c in containers_of(st, &app).await {
        let svc = c["Service"].as_str().unwrap_or("").to_string();
        let name = c["Name"].as_str().or(c["Names"].as_str()).unwrap_or("").to_string();
        let reference = c["Image"].as_str().unwrap_or("").to_string();
        if svc.is_empty() || name.is_empty() {
            continue;
        }
        if let Ok(imgid) = cmd::run("docker", &["inspect", "--format", "{{.Image}}", &name]).await {
            let tag = format!("nasbyoni-snap/{}-{}:{}", app.to_lowercase(), svc.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-"), sid);
            if cmd::run("docker", &["tag", imgid.trim(), &tag]).await.is_ok() {
                images.insert(svc, (reference, tag));
            }
        }
    }

    let appdata = PathBuf::from(format!("{}/{}", st.cfg.appdata_dir, app));
    let size = if appdata.is_dir() { du(&appdata) } else { 0 };
    let with_data = appdata.is_dir() && data.unwrap_or(size <= AUTO_DATA_MAX);
    if with_data {
        // l'appli est mise en pause le temps de la copie (bases de données cohérentes)
        let paused = kind == "manual" && compose(&["-p", &app, "-f", &compose_file, "pause"]).await.is_ok();
        let r = cmd::run("tar", &["-C", &st.cfg.appdata_dir, "--zstd", "-cpf", &dir.join("appdata.tar.zst").to_string_lossy(), &app]).await;
        let r = match r {
            Ok(o) => Ok(o),
            Err(_) => {
                let _ = std::fs::remove_file(dir.join("appdata.tar.zst"));
                cmd::run("tar", &["-C", &st.cfg.appdata_dir, "-czpf", &dir.join("appdata.tar.gz").to_string_lossy(), &app]).await
            }
        };
        if paused {
            let _ = compose(&["-p", &app, "-f", &compose_file, "unpause"]).await;
        }
        r?;
    }
    let m = SnapMeta {
        id: sid, app: app.clone(), at, kind: kind.into(), reason: reason.into(), with_data, data_size: size, images,
        title, icon, port, scheme, index_path, source,
    };
    std::fs::write(dir.join("meta.json"), serde_json::to_string_pretty(&m)?)?;
    Ok(m)
}

/// Version prise avant une modification de l'utilisateur (n'empêche jamais la modification).
pub async fn before_change(st: &AppState, app: &str, reason: &str) {
    if let Err(e) = take(st, app, "change", reason, None).await {
        tracing::warn!("version de {app} avant modification impossible : {e}");
    }
}

async fn remove_snap(st: &AppState, m: &SnapMeta) {
    for (_, (_, tag)) in &m.images {
        let _ = cmd::run("docker", &["rmi", tag]).await;
    }
    let _ = std::fs::remove_dir_all(root(st, &m.app).join(&m.id));
}

pub async fn restore(st: &AppState, app: &str, sid: &str, config: bool, data: bool) -> anyhow::Result<String> {
    let snaps = list(st, app);
    let m = snaps.iter().find(|s| s.id == sid).ok_or_else(|| anyhow::anyhow!("version introuvable"))?.clone();
    let dir = root(st, app).join(&m.id);
    // filet de sécurité : l'état actuel est gardé avant de revenir en arrière
    let _ = take(st, app, "change", &format!("avant restauration de la version du {}", fmt_date(m.at)), Some(data)).await;
    let cf = app_compose(st, app);
    let envf = format!("{}/.env", app_dir(st, app));
    compose(&["-p", app, "-f", &cf, "--env-file", &envf, "down", "--remove-orphans"]).await.ok();
    if config {
        std::fs::create_dir_all(app_dir(st, app))?;
        std::fs::copy(dir.join("docker-compose.yml"), &cf)?;
        if dir.join("env").exists() {
            std::fs::copy(dir.join("env"), &envf)?;
        }
        for (_, (reference, tag)) in &m.images {
            if !reference.is_empty() {
                let _ = cmd::run("docker", &["tag", tag, reference]).await;
            }
        }
        st.db().execute(
            "INSERT INTO apps(id,title,icon,port,scheme,index_path,source,installed_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, icon=excluded.icon, port=excluded.port, scheme=excluded.scheme, index_path=excluded.index_path",
            rusqlite::params![app, m.title, m.icon, m.port, m.scheme, m.index_path, m.source, db::now()],
        )?;
    }
    if data && m.with_data {
        let target = PathBuf::from(format!("{}/{}", st.cfg.appdata_dir, app));
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        let (arch, flag) = if dir.join("appdata.tar.zst").exists() { (dir.join("appdata.tar.zst"), "--zstd") } else { (dir.join("appdata.tar.gz"), "-z") };
        cmd::run("tar", &["-C", &st.cfg.appdata_dir, flag, "-xpf", &arch.to_string_lossy()]).await?;
    }
    compose(&["-p", app, "-f", &cf, "--env-file", &envf, "up", "-d", "--remove-orphans"]).await?;
    Ok(format!("{} remise à la version du {}", m.title, fmt_date(m.at)))
}

fn fmt_date(ts: i64) -> String {
    std::process::Command::new("date").args(["-d", &format!("@{ts}"), "+%d/%m/%Y %H:%M"]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| ts.to_string())
}

/// Supprime les versions automatiques de plus de 30 jours (les sauvegardes manuelles restent).
pub async fn purge(st: &AppState) {
    let limit = db::now() - KEEP_DAYS * 86400;
    let Ok(rd) = std::fs::read_dir(format!("{}/.nasbyoni/app-snapshots", st.cfg.data_root)) else { return };
    for e in rd.flatten() {
        let app = e.file_name().to_string_lossy().to_string();
        for m in list(st, &app) {
            if m.kind != "manual" && m.at < limit {
                remove_snap(st, &m).await;
            }
        }
    }
}

// ------------------------------------------------------------------ mise à jour automatique

#[derive(Serialize, Deserialize, Clone)]
pub struct AutoCfg {
    #[serde(default)]
    pub apps: BTreeMap<String, bool>,
    #[serde(default = "four")]
    pub hour: u32,
    #[serde(default)]
    pub last_day: String,
}
fn four() -> u32 { 4 }
impl Default for AutoCfg {
    fn default() -> Self { AutoCfg { apps: BTreeMap::new(), hour: 4, last_day: String::new() } }
}

pub fn auto_cfg(st: &AppState) -> AutoCfg {
    db::get_setting(&st.db(), "app_autoupdate").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save_auto(st: &AppState, c: &AutoCfg) {
    let _ = db::set_setting(&st.db(), "app_autoupdate", &serde_json::to_string(c).unwrap_or_default());
}

async fn image_ids(st: &AppState, app: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for c in containers_of(st, app).await {
        let name = c["Name"].as_str().or(c["Names"].as_str()).unwrap_or("").to_string();
        let reference = c["Image"].as_str().unwrap_or("").to_string();
        if let Ok(id) = cmd::run("docker", &["inspect", "--format", "{{.Image}}", &name]).await {
            m.insert(reference, id.trim().to_string());
        }
    }
    m
}

async fn healthy(st: &AppState, app: &str) -> bool {
    let cs = containers_of(st, app).await;
    !cs.is_empty() && cs.iter().all(|c| {
        c["State"].as_str() == Some("running") && c["Health"].as_str().map(|h| h != "unhealthy").unwrap_or(true)
    })
}

/// Met à jour une appli avec filet : version, pull, redémarrage, contrôle, retour arrière.
pub async fn safe_update(st: &AppState, app: &str, reason: &str) -> anyhow::Result<String> {
    let cf = app_compose(st, app);
    let envf = format!("{}/.env", app_dir(st, app));
    let before = image_ids(st, app).await;
    compose(&["-p", app, "-f", &cf, "--env-file", &envf, "pull"]).await?;
    // nouvelle image disponible ?
    let mut changed = false;
    for (reference, id) in &before {
        let new = cmd::run("docker", &["image", "inspect", "--format", "{{.Id}}", reference]).await.unwrap_or_default();
        if !new.trim().is_empty() && new.trim() != id {
            changed = true;
        }
    }
    if !changed && !before.is_empty() {
        crate::appupdates::clear(st, app);
        return Ok(format!("{app} est déjà à jour"));
    }
    let snap = take(st, app, "update", reason, None).await?;
    compose(&["-p", app, "-f", &cf, "--env-file", &envf, "up", "-d", "--remove-orphans"]).await?;
    for _ in 0..12 {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        if healthy(st, app).await {
            // après 60 s on vérifie encore une fois que rien n'a planté
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            if healthy(st, app).await {
                crate::appupdates::clear(st, app);
                return Ok(format!("{app} mise à jour"));
            }
        }
    }
    let _ = restore(st, app, &snap.id, true, false).await;
    anyhow::bail!("{app} ne démarrait plus après la mise à jour : l'ancienne version a été remise")
}

pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
            if st.cfg.dev_mode {
                continue;
            }
            purge(&st).await;
            let mut c = auto_cfg(&st);
            let now = chrono_like();
            if now.1 != c.hour || c.last_day == now.0 {
                continue;
            }
            c.last_day = now.0.clone();
            save_auto(&st, &c);
            for (app, on) in c.apps.clone() {
                if !on || !std::path::Path::new(&app_compose(&st, &app)).exists() {
                    continue;
                }
                match safe_update(&st, &app, "avant mise à jour automatique").await {
                    Ok(msg) if msg.ends_with("mise à jour") => crate::notify::send(&st, crate::notify::Level::Info, "update", &format!("{app} mise à jour"), "Mise à jour automatique réussie.", None, 0),
                    Ok(_) => {}
                    Err(e) => crate::notify::send(&st, crate::notify::Level::Warning, "update", &format!("Mise à jour de {app} annulée"), &e.to_string(), None, 0),
                }
            }
        }
    });
}

/// (date du jour AAAA-MM-JJ, heure locale)
fn chrono_like() -> (String, u32) {
    let out = std::process::Command::new("date").arg("+%F %H").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut it = out.split_whitespace();
    let d = it.next().unwrap_or("").to_string();
    let h = it.next().and_then(|h| h.parse().ok()).unwrap_or(99);
    (d, h)
}

// ------------------------------------------------------------------ API

async fn get_list(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let c = auto_cfg(&st);
    let appdata = PathBuf::from(format!("{}/{}", st.cfg.appdata_dir, id));
    let total: u64 = list(&st, &id).iter().map(|m| du(&root(&st, &id).join(&m.id))).sum();
    Ok(Json(json!({
        "items": list(&st, &id), "auto_update": c.apps.get(&id).copied().unwrap_or(false), "hour": c.hour,
        "keep_days": KEEP_DAYS, "appdata": appdata, "appdata_size": if appdata.is_dir() { du(&appdata) } else { 0 }, "total": total,
    })))
}

#[derive(Deserialize)]
struct TakeReq {
    #[serde(default = "yes")]
    data: bool,
}
fn yes() -> bool { true }

async fn post_take(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(r): Json<TakeReq>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let st2 = st.clone();
    let id2 = id.clone();
    let job = st.jobs.spawn("app", &format!("Sauvegarde de {id}"), move |_j, _jid| async move {
        let m = take(&st2, &id2, "manual", "sauvegarde manuelle", Some(r.data)).await?;
        Ok(format!("{} sauvegardée{}", id2, if m.with_data { " (avec ses données)" } else { "" }))
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct RestoreReq {
    #[serde(default = "yes")]
    config: bool,
    #[serde(default)]
    data: bool,
}
async fn post_restore(_a: AdminUser, State(st): State<AppState>, Path((id, sid)): Path<(String, String)>, Json(r): Json<RestoreReq>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    if !list(&st, &id).iter().any(|m| m.id == sid) {
        return Err(ApiError::not_found("version introuvable"));
    }
    let st2 = st.clone();
    let id2 = id.clone();
    let job = st.jobs.spawn("app", &format!("Restauration de {id}"), move |_j, _jid| async move {
        restore(&st2, &id2, &sid, r.config, r.data).await
    });
    Ok(Json(json!({ "job": job })))
}

async fn del_snap(_a: AdminUser, State(st): State<AppState>, Path((id, sid)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let m = list(&st, &id).into_iter().find(|m| m.id == sid).ok_or_else(|| ApiError::not_found("version introuvable"))?;
    remove_snap(&st, &m).await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct AutoReq {
    enabled: Option<bool>,
    hour: Option<u32>,
}
async fn put_auto(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(r): Json<AutoReq>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let mut c = auto_cfg(&st);
    if let Some(e) = r.enabled {
        c.apps.insert(id, e);
    }
    if let Some(h) = r.hour {
        if h > 23 {
            return Err(ApiError::bad("heure invalide"));
        }
        c.hour = h;
    }
    save_auto(&st, &c);
    Ok(Json(json!({ "ok": true })))
}

async fn get_auto(_a: AdminUser, State(st): State<AppState>) -> Json<AutoCfg> {
    Json(auto_cfg(&st))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/apps/autoupdate", get(get_auto))
        .route("/apps/:id/snapshots", get(get_list).post(post_take))
        .route("/apps/:id/snapshots/:sid/restore", post(post_restore))
        .route("/apps/:id/snapshots/:sid", delete(del_snap))
        .route("/apps/:id/autoupdate", axum::routing::put(put_auto))
}
