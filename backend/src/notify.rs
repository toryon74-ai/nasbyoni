//! Notifications : e-mail (SMTP), Discord, ntfy (push instantané sur téléphone) et appli Android nasbyoni.
//!
//! Surveillance toutes les 5 minutes :
//! - disque en panne : RAID dégradé, disque d'un volume absent ;
//! - SMART : test de santé en échec, secteurs réalloués / en attente qui augmentent ;
//! - température : disque bien plus chaud que la moyenne des autres, ou au-dessus du maximum ;
//! - mise à jour de nasbyoni disponible (envoyé par le vérificateur de mises à jour).
//! Chaque alerte n'est renvoyée qu'après un délai, et un message « réglé » part quand tout redevient normal.

use crate::{
    auth::{AdminUser, AuthUser},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{FromRequestParts, Path, Query, State},
    http::request::Parts,
    routing::{delete, get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Warning,
    Critical,
    Ok,
}

impl Level {
    fn as_str(&self) -> &'static str {
        match self { Level::Info => "info", Level::Warning => "warning", Level::Critical => "critical", Level::Ok => "ok" }
    }
    fn color(&self) -> u32 {
        match self { Level::Info => 0x7c5cff, Level::Warning => 0xffb547, Level::Critical => 0xff4d6d, Level::Ok => 0x2fd18b }
    }
    fn emoji(&self) -> &'static str {
        match self { Level::Info => "ℹ️", Level::Warning => "⚠️", Level::Critical => "🚨", Level::Ok => "✅" }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Email {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// starttls | tls | none
    pub security: String,
    pub username: String,
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Discord {
    pub enabled: bool,
    pub webhook: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Ntfy {
    pub enabled: bool,
    pub server: String,
    pub topic: String,
}
impl Default for Ntfy {
    fn default() -> Self { Ntfy { enabled: false, server: "https://ntfy.sh".into(), topic: String::new() } }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Events {
    pub disk_fail: bool,
    pub smart: bool,
    pub temp: bool,
    pub update: bool,
    pub backup: bool,
    /// écart en °C au-dessus de la moyenne des autres disques
    pub temp_delta: f64,
    /// seuil absolu en °C (disques durs ; +10 °C pour les NVMe)
    pub temp_max: f64,
}
impl Default for Events {
    fn default() -> Self { Events { disk_fail: true, smart: true, temp: true, update: true, backup: true, temp_delta: 10.0, temp_max: 58.0 } }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Conf {
    #[serde(default)]
    pub email: Email,
    #[serde(default)]
    pub discord: Discord,
    #[serde(default)]
    pub ntfy: Ntfy,
    #[serde(default)]
    pub events: Events,
}

fn load(st: &AppState) -> Conf {
    db::get_setting(&st.db(), "notify").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn secret(st: &AppState, k: &str) -> String {
    db::get_setting(&st.db(), &format!("notify_secret_{k}")).unwrap_or_default()
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "nasbyoni".into())
}

/// Délai anti-répétition par alerte (clé → dernier envoi)
fn sent() -> &'static std::sync::Mutex<HashMap<String, i64>> {
    static S: std::sync::OnceLock<std::sync::Mutex<HashMap<String, i64>>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Envoie une notification sur tous les canaux actifs et l'enregistre pour les appareils.
/// `key` + `cooldown_secs` évitent de répéter la même alerte (u64::MAX = une seule fois).
pub fn send(st: &AppState, level: Level, kind: &str, title: &str, body: &str, key: Option<&str>, cooldown_secs: u64) {
    let now = db::now();
    if let Some(k) = key {
        let mut m = sent().lock().unwrap();
        if let Some(last) = m.get(k) {
            if cooldown_secs == u64::MAX || (now - last) < cooldown_secs as i64 {
                return;
            }
        }
        m.insert(k.to_string(), now);
        persist_sent(st, &m);
    }
    let c = load(st);
    let enabled = match kind {
        "disk" => c.events.disk_fail, "smart" => c.events.smart, "temp" => c.events.temp,
        "update" => c.events.update, "backup" => c.events.backup, _ => true,
    };
    let _ = st.db().execute("INSERT INTO notifications(at,level,kind,title,body) VALUES(?1,?2,?3,?4,?5)",
        rusqlite::params![now, level.as_str(), kind, title, body]);
    let _ = st.db().execute("DELETE FROM notifications WHERE id NOT IN (SELECT id FROM notifications ORDER BY id DESC LIMIT 500)", []);
    if !enabled {
        return;
    }
    let st = st.clone();
    let (title, body) = (title.to_string(), body.to_string());
    tokio::spawn(async move {
        if let Err(e) = deliver(&st, &c, level, &title, &body).await {
            tracing::warn!("notification : {e:#}");
        }
    });
}

fn persist_sent(st: &AppState, m: &HashMap<String, i64>) {
    let _ = db::set_setting(&st.db(), "notify_sent", &serde_json::to_string(m).unwrap_or_default());
}

async fn deliver(st: &AppState, c: &Conf, level: Level, title: &str, body: &str) -> anyhow::Result<Vec<String>> {
    let host = hostname();
    let mut errs = vec![];
    let mut ok = vec![];
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build()?;
    if c.discord.enabled && !c.discord.webhook.is_empty() {
        let r = http.post(&c.discord.webhook).json(&json!({
            "username": "nasbyoni",
            "embeds": [{ "title": format!("{} {title}", level.emoji()), "description": body, "color": level.color(),
                "footer": { "text": host }, "timestamp": chrono::Utc::now().to_rfc3339() }],
        })).send().await;
        match r { Ok(r) if r.status().is_success() => ok.push("Discord".into()), Ok(r) => errs.push(format!("Discord : HTTP {}", r.status())), Err(e) => errs.push(format!("Discord : {e}")) }
    }
    if c.ntfy.enabled && !c.ntfy.topic.is_empty() {
        let url = format!("{}/{}", c.ntfy.server.trim_end_matches('/'), c.ntfy.topic);
        let mut rq = http.post(&url).header("Title", format!("{host} : {title}"))
            .header("Priority", match level { Level::Critical => "urgent", Level::Warning => "high", _ => "default" })
            .header("Tags", match level { Level::Critical => "rotating_light", Level::Warning => "warning", Level::Ok => "white_check_mark", _ => "floppy_disk" })
            .body(body.to_string());
        let tok = secret(st, "ntfy");
        if !tok.is_empty() { rq = rq.bearer_auth(tok); }
        match rq.send().await { Ok(r) if r.status().is_success() => ok.push("ntfy".into()), Ok(r) => errs.push(format!("ntfy : HTTP {}", r.status())), Err(e) => errs.push(format!("ntfy : {e}")) }
    }
    if c.email.enabled && !c.email.host.is_empty() && !c.email.to.is_empty() {
        match send_mail(st, &c.email, &format!("[{host}] {title}"), &format!("{body}\n\n— {host} (nasbyoni)")).await {
            Ok(()) => ok.push("e-mail".into()),
            Err(e) => errs.push(format!("e-mail : {e:#}")),
        }
    }
    if !errs.is_empty() {
        anyhow::bail!("{}", errs.join(" · "));
    }
    Ok(ok)
}

async fn send_mail(st: &AppState, e: &Email, subject: &str, body: &str) -> anyhow::Result<()> {
    use lettre::{message::header::ContentType, transport::smtp::authentication::Credentials, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
    let from = if e.from.is_empty() { e.username.clone() } else { e.from.clone() };
    let mut b = Message::builder().from(from.parse()?).subject(subject).header(ContentType::TEXT_PLAIN);
    for to in e.to.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        b = b.to(to.parse()?);
    }
    let msg = b.body(body.to_string())?;
    let builder = match e.security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&e.host)?,
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&e.host),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&e.host)?,
    };
    let port = if e.port > 0 { e.port } else if e.security == "tls" { 465 } else if e.security == "none" { 25 } else { 587 };
    let mut builder = builder.port(port).timeout(Some(std::time::Duration::from_secs(20)));
    if !e.username.is_empty() {
        builder = builder.credentials(Credentials::new(e.username.clone(), secret(st, "smtp")));
    }
    builder.build().send(msg).await?;
    Ok(())
}

// ---------------------------------------------------------------- surveillance

#[derive(Serialize, Deserialize, Default)]
struct Baseline {
    /// numéro de série → (réalloués, en attente)
    smart: HashMap<String, (u64, u64)>,
    /// alertes actuellement en cours (pour envoyer « réglé »)
    active: Vec<String>,
}

fn md_degraded() -> Vec<(String, String)> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir("/sys/block") {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.starts_with("md") { continue; }
            let deg = std::fs::read_to_string(format!("/sys/block/{n}/md/degraded")).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
            let action = std::fs::read_to_string(format!("/sys/block/{n}/md/sync_action")).unwrap_or_default();
            if deg > 0 {
                v.push((n.clone(), format!("{deg} disque(s) manquant(s) ou en panne{}", if action.trim() == "recover" { " — reconstruction en cours" } else { "" })));
            }
        }
    }
    v
}

async fn check(st: &AppState) {
    let c = load(st);
    let mut base: Baseline = db::get_setting(&st.db(), "notify_baseline").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut active: Vec<String> = vec![];

    // RAID dégradé
    for (md, why) in md_degraded() {
        let pool = crate::storage::load_pools(st).into_iter().find(|p| p.md_dev.as_deref().map(|d| d.ends_with(&md)).unwrap_or(false)).map(|p| p.name).unwrap_or_else(|| md.clone());
        let key = format!("raid:{md}");
        active.push(key.clone());
        send(st, Level::Critical, "disk", &format!("Volume « {pool} » dégradé"),
            &format!("{why}. Vos données sont encore lisibles mais ne sont plus protégées : remplacez le disque au plus vite (Stockage › Volumes)."),
            Some(&key), 12 * 3600);
    }
    // disque d'un volume disparu
    let disks = crate::storage::list_disks(st).await.unwrap_or_default();
    for p in crate::storage::load_pools(st) {
        for dev in &p.devices {
            if !std::path::Path::new(dev).exists() {
                let key = format!("missing:{dev}");
                active.push(key.clone());
                send(st, Level::Critical, "disk", &format!("Disque absent du volume « {} »", p.name),
                    &format!("Le disque {dev} ne répond plus (débranché ou en panne)."), Some(&key), 12 * 3600);
            }
        }
    }
    // SMART et températures
    let mut temps: Vec<(String, String, f64, bool)> = vec![];
    for d in disks.iter().filter(|d| !d.removable) {
        let h = crate::hardware::disk_health(&d.name).await;
        if h["asleep"] == true { continue; }
        let id = if d.serial.is_empty() { d.name.clone() } else { d.serial.clone() };
        let label = format!("{} ({})", d.model, d.path);
        if h["passed"] == false {
            let key = format!("smart:{id}");
            active.push(key.clone());
            send(st, Level::Critical, "smart", &format!("Disque en fin de vie : {label}"),
                "Le test de santé SMART du disque est en échec. Sauvegardez vos données et remplacez-le.", Some(&key), 24 * 3600);
        }
        // secteurs défectueux : lecture complète seulement si le disque est déjà réveillé
        let (_, out, _) = crate::cmd::try_run("smartctl", &["-j", "-n", "standby", "-A", &d.path]).await;
        let s: Value = serde_json::from_str(&out).unwrap_or(json!({}));
        let attr = |id: u64| s["ata_smart_attributes"]["table"].as_array().and_then(|t| t.iter().find(|a| a["id"] == id)).and_then(|a| a["raw"]["value"].as_u64());
        let realloc = attr(5).unwrap_or(0) + s["nvme_smart_health_information_log"]["media_errors"].as_u64().unwrap_or(0);
        let pending = attr(197).unwrap_or(0);
        if let Some((r0, p0)) = base.smart.get(&id).copied() {
            if realloc > r0 || pending > p0 {
                send(st, Level::Warning, "smart", &format!("Secteurs défectueux en hausse : {label}"),
                    &format!("Secteurs réalloués : {r0} → {realloc}, en attente : {p0} → {pending}. Le disque s'use : lancez un test approfondi (Stockage › Disques › Santé) et prévoyez son remplacement."),
                    Some(&format!("sectors:{id}:{realloc}:{pending}")), u64::MAX);
            }
        }
        base.smart.insert(id.clone(), (realloc.max(base.smart.get(&id).map(|x| x.0).unwrap_or(0)), pending));
        if let Some(t) = h["temp"].as_f64() {
            temps.push((id, label, t, d.kind == "nvme"));
        }
    }
    for (i, (id, label, t, nvme)) in temps.iter().enumerate() {
        let others: Vec<f64> = temps.iter().enumerate().filter(|(j, x)| *j != i && x.3 == *nvme).map(|(_, x)| x.2).collect();
        let max = c.events.temp_max + if *nvme { 12.0 } else { 0.0 };
        let avg = if others.is_empty() { None } else { Some(others.iter().sum::<f64>() / others.len() as f64) };
        let hot_vs_avg = avg.map(|a| *t >= a + c.events.temp_delta && *t >= 45.0).unwrap_or(false);
        if *t >= max || hot_vs_avg {
            let key = format!("temp:{id}");
            active.push(key.clone());
            let why = match avg {
                Some(a) if hot_vs_avg => format!("{t:.0} °C, soit {:.0} °C de plus que la moyenne des autres disques ({a:.0} °C).", t - a),
                _ => format!("{t:.0} °C (maximum conseillé : {max:.0} °C)."),
            };
            send(st, Level::Warning, "temp", &format!("Disque trop chaud : {label}"),
                &format!("{why} Vérifiez la ventilation et la poussière."), Some(&key), 6 * 3600);
        }
    }
    // alertes réglées
    for k in base.active.iter().filter(|k| !active.contains(k)) {
        let what = if k.starts_with("raid:") { "Le volume est de nouveau protégé (RAID complet)." } else if k.starts_with("temp:") { "La température du disque est revenue à la normale." } else if k.starts_with("missing:") { "Le disque est de nouveau présent." } else { continue };
        send(st, Level::Ok, if k.starts_with("temp:") { "temp" } else { "disk" }, "Problème réglé", what, None, 0);
        sent().lock().unwrap().remove(k);
    }
    base.active = active;
    let _ = db::set_setting(&st.db(), "notify_baseline", &serde_json::to_string(&base).unwrap_or_default());
}

pub fn spawn(st: AppState) {
    if let Some(m) = db::get_setting(&st.db(), "notify_sent").and_then(|s| serde_json::from_str::<HashMap<String, i64>>(&s).ok()) {
        *sent().lock().unwrap() = m;
    }
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        loop {
            if !st.cfg.dev_mode {
                check(&st).await;
            }
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        }
    });
}

// ---------------------------------------------------------------- appareils (appli Android)

fn hash(t: &str) -> String {
    hex::encode(Sha256::digest(t.as_bytes()))
}

/// Appareil authentifié par son jeton (en-tête X-Device-Token) : seulement pour les notifications
/// et l'envoi de fichiers depuis le téléphone, avec les droits de son propriétaire.
pub struct DeviceUser {
    pub device_id: i64,
    pub user: AuthUser,
}

#[axum::async_trait]
impl FromRequestParts<AppState> for DeviceUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let tok = parts.headers.get("x-device-token").and_then(|v| v.to_str().ok()).ok_or_else(|| ApiError::unauthorized("appareil non connecté"))?;
        if tok.len() != 64 {
            return Err(ApiError::unauthorized("jeton d'appareil invalide"));
        }
        let db = st.db();
        let r: Option<(i64, i64, String, String, String, i64)> = db.query_row(
            "SELECT d.id, u.id, u.username, u.role, u.lang, u.totp_enabled FROM devices d JOIN users u ON u.id=d.user_id WHERE d.token_hash=?1",
            [hash(tok)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).ok();
        let (did, uid, username, role, lang, totp) = r.ok_or_else(|| ApiError::unauthorized("appareil révoqué"))?;
        let _ = db.execute("UPDATE devices SET last_seen=?1 WHERE id=?2", rusqlite::params![db::now(), did]);
        Ok(DeviceUser { device_id: did, user: AuthUser { id: uid, username, role, lang, totp_enabled: totp != 0 } })
    }
}

#[derive(Deserialize)]
struct NewDevice {
    name: String,
}

async fn add_device(u: AuthUser, State(st): State<AppState>, Json(d): Json<NewDevice>) -> ApiResult<Json<Value>> {
    let name: String = d.name.trim().chars().take(60).collect();
    let mut b = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut b);
    let tok = hex::encode(b);
    st.db().execute("INSERT INTO devices(user_id,name,token_hash,created_at) VALUES(?1,?2,?3,?4)",
        rusqlite::params![u.id, if name.is_empty() { "Téléphone".to_string() } else { name }, hash(&tok), db::now()])?;
    let last: i64 = st.db().query_row("SELECT COALESCE(MAX(id),0) FROM notifications", [], |r| r.get(0))?;
    Ok(Json(json!({ "token": tok, "since": last, "admin": u.is_admin() })))
}

async fn list_devices(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let db = st.db();
    let mut s = db.prepare("SELECT d.id, d.name, u.username, d.created_at, d.last_seen FROM devices d JOIN users u ON u.id=d.user_id WHERE ?1 OR d.user_id=?2 ORDER BY d.id DESC")?;
    let rows: Vec<Value> = s.query_map(rusqlite::params![u.is_admin(), u.id], |r| Ok(json!({
        "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "user": r.get::<_, String>(2)?, "created_at": r.get::<_, i64>(3)?, "last_seen": r.get::<_, Option<i64>>(4)?,
    })))?.filter_map(|x| x.ok()).collect();
    Ok(Json(json!(rows)))
}

async fn remove_device(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let n = st.db().execute("DELETE FROM devices WHERE id=?1 AND (?2 OR user_id=?3)", rusqlite::params![id, u.is_admin(), u.id])?;
    if n == 0 {
        return Err(ApiError::not_found("appareil introuvable"));
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Since {
    #[serde(default)]
    since: i64,
}

/// Notifications pour l'appli Android (les alertes système ne vont qu'aux appareils des administrateurs).
async fn device_poll(d: DeviceUser, State(st): State<AppState>, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    if !d.user.is_admin() {
        return Ok(Json(json!({ "items": [], "last": q.since })));
    }
    let db = st.db();
    let mut s = db.prepare("SELECT id, at, level, kind, title, body FROM notifications WHERE id > ?1 ORDER BY id LIMIT 20")?;
    let items: Vec<Value> = s.query_map([q.since], |r| Ok(json!({
        "id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "level": r.get::<_, String>(2)?, "kind": r.get::<_, String>(3)?, "title": r.get::<_, String>(4)?, "body": r.get::<_, String>(5)?,
    })))?.filter_map(|x| x.ok()).collect();
    let last = items.last().and_then(|i| i["id"].as_i64()).unwrap_or(q.since);
    let _ = d.device_id;
    Ok(Json(json!({ "items": items, "last": last, "host": hostname() })))
}

// ---------------------------------------------------------------- réglages

async fn get_conf(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    Ok(Json(json!({ "config": c, "has_smtp_password": !secret(&st, "smtp").is_empty(), "has_ntfy_token": !secret(&st, "ntfy").is_empty() })))
}

#[derive(Deserialize)]
struct PutConf {
    #[serde(flatten)]
    c: Conf,
    #[serde(default)]
    smtp_password: Option<String>,
    #[serde(default)]
    ntfy_token: Option<String>,
}

async fn put_conf(_a: AdminUser, State(st): State<AppState>, Json(p): Json<PutConf>) -> ApiResult<Json<Value>> {
    let c = p.c;
    if c.discord.enabled && !c.discord.webhook.starts_with("https://discord.com/api/webhooks/") && !c.discord.webhook.starts_with("https://discordapp.com/api/webhooks/") {
        return Err(ApiError::bad("l'adresse du webhook Discord doit commencer par https://discord.com/api/webhooks/"));
    }
    if c.ntfy.enabled && (!c.ntfy.server.starts_with("http") || c.ntfy.topic.is_empty() || !c.ntfy.topic.chars().all(|x| x.is_ascii_alphanumeric() || "-_".contains(x))) {
        return Err(ApiError::bad("serveur ou sujet ntfy invalide (lettres, chiffres, - et _)"));
    }
    if c.email.enabled && (c.email.host.is_empty() || c.email.to.is_empty()) {
        return Err(ApiError::bad("serveur SMTP et destinataire requis"));
    }
    if !(3.0..=40.0).contains(&c.events.temp_delta) || !(35.0..=90.0).contains(&c.events.temp_max) {
        return Err(ApiError::bad("seuils de température invalides"));
    }
    db::set_setting(&st.db(), "notify", &serde_json::to_string(&c)?)?;
    if let Some(pw) = p.smtp_password.filter(|s| !s.is_empty()) {
        db::set_setting(&st.db(), "notify_secret_smtp", &pw)?;
    }
    if let Some(t) = p.ntfy_token {
        db::set_setting(&st.db(), "notify_secret_ntfy", &t)?;
    }
    Ok(Json(json!({ "ok": true })))
}

async fn test(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = load(&st);
    let _ = st.db().execute("INSERT INTO notifications(at,level,kind,title,body) VALUES(?1,'info','test','Notification de test','Si vous lisez ceci, les notifications fonctionnent.')", [db::now()]);
    match deliver(&st, &c, Level::Info, "Notification de test", "Si vous lisez ceci, les notifications de votre NAS fonctionnent.").await {
        Ok(ok) if ok.is_empty() => Ok(Json(json!({ "ok": true, "message": "Aucun canal activé (l'appli Android recevra quand même le test)." }))),
        Ok(ok) => Ok(Json(json!({ "ok": true, "message": format!("Envoyée : {}", ok.join(", ")) }))),
        Err(e) => Err(ApiError::bad(e.to_string())),
    }
}

async fn history(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let db = st.db();
    let mut s = db.prepare("SELECT id, at, level, kind, title, body FROM notifications ORDER BY id DESC LIMIT 100")?;
    let items: Vec<Value> = s.query_map([], |r| Ok(json!({
        "id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "level": r.get::<_, String>(2)?, "kind": r.get::<_, String>(3)?, "title": r.get::<_, String>(4)?, "body": r.get::<_, String>(5)?,
    })))?.filter_map(|x| x.ok()).collect();
    Ok(Json(json!(items)))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/notify/config", get(get_conf).put(put_conf))
        .route("/notify/test", post(test))
        .route("/notify/history", get(history))
        .route("/notify/devices", get(list_devices).post(add_device))
        .route("/notify/devices/:id", delete(remove_device))
        .route("/device/poll", get(device_poll))
}
