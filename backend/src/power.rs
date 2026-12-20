//! Mise en veille des disques (avec planning) et planning d'extinction / rallumage du NAS.

use crate::{
    auth::AdminUser,
    cmd, db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use chrono::{Datelike, Local, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct PowerConf {
    /// minutes d'inactivité avant la veille, par numéro de série du disque (0 = jamais)
    #[serde(default)]
    pub spindown: HashMap<String, u32>,
    /// valeur par défaut pour les disques durs non listés
    #[serde(default)]
    pub default_spindown: u32,
    /// plage horaire de veille forcée (ex. la nuit) : les disques inactifs sont endormis aussitôt
    #[serde(default)]
    pub night: Window,
    /// planning d'extinction / rallumage automatique du NAS
    #[serde(default)]
    pub schedule: Window,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Window {
    pub enabled: bool,
    /// "01:00"
    pub from: String,
    /// "07:00"
    pub to: String,
    /// jours concernés : 0 = lundi … 6 = dimanche (vide = tous)
    #[serde(default)]
    pub days: Vec<u32>,
}

impl Default for Window {
    fn default() -> Self {
        Window { enabled: false, from: "01:00".into(), to: "07:00".into(), days: vec![] }
    }
}

fn load(st: &AppState) -> PowerConf {
    db::get_setting(&st.db(), "power").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// hdparm -S : 1..240 = n × 5 s ; 241..251 = (n − 240) × 30 min
fn hdparm_value(min: u32) -> u32 {
    match min {
        0 => 0,
        1..=20 => min * 12,
        _ => (240 + (min + 29) / 30).min(251),
    }
}

async fn rotational_disks(st: &AppState) -> Vec<(String, String, String)> {
    crate::storage::list_disks(st)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.rotational && !d.system)
        .map(|d| { let k = if d.serial.is_empty() { d.name.clone() } else { d.serial.clone() }; (d.name, d.path, k) })
        .collect()
}

pub async fn apply(st: &AppState) {
    if st.cfg.dev_mode {
        return;
    }
    let c = load(st);
    for (_, path, serial) in rotational_disks(st).await {
        let min = c.spindown.get(&serial).copied().unwrap_or(c.default_spindown);
        let _ = cmd::run("hdparm", &["-S", &hdparm_value(min).to_string(), &path]).await;
    }
}

fn in_window(w: &Window, now: chrono::DateTime<Local>) -> bool {
    if !w.enabled {
        return false;
    }
    let (Ok(a), Ok(b)) = (NaiveTime::parse_from_str(&w.from, "%H:%M"), NaiveTime::parse_from_str(&w.to, "%H:%M")) else { return false };
    let t = now.time();
    let day = now.weekday().num_days_from_monday();
    let day_ok = |d: u32| w.days.is_empty() || w.days.contains(&d);
    if a <= b {
        day_ok(day) && t >= a && t < b
    } else {
        // plage à cheval sur minuit (22:00 → 06:00) : jour de début
        (t >= a && day_ok(day)) || (t < b && day_ok((day + 6) % 7))
    }
}

fn sectors(name: &str) -> u64 {
    std::fs::read_to_string("/proc/diskstats")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            (c.get(2) == Some(&name)).then(|| c[5].parse::<u64>().unwrap_or(0) + c[9].parse::<u64>().unwrap_or(0))
        })
        .unwrap_or(0)
}

pub async fn disk_state(path: &str) -> String {
    let out = cmd::run("hdparm", &["-C", path]).await.unwrap_or_default();
    if out.contains("standby") { "standby".into() } else if out.contains("idle") { "idle".into() } else if out.contains("active") { "active".into() } else { "unknown".into() }
}

/// Toutes les 5 minutes : veille forcée la nuit, extinction programmée.
pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        let mut last: HashMap<String, u64> = HashMap::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
            if st.cfg.dev_mode {
                continue;
            }
            let c = load(&st);
            let now = Local::now();
            if in_window(&c.night, now) {
                for (name, path, _) in rotational_disks(&st).await {
                    let s = sectors(&name);
                    if last.get(&name) == Some(&s) && disk_state(&path).await != "standby" {
                        let _ = cmd::run("hdparm", &["-y", &path]).await;
                        tracing::info!("veille forcée de {path} (planning)");
                    }
                    last.insert(name, s);
                }
            }
            // extinction programmée : à l'heure « from », réveil programmé à « to »
            if c.schedule.enabled {
                if let Ok(a) = NaiveTime::parse_from_str(&c.schedule.from, "%H:%M") {
                    let day_ok = c.schedule.days.is_empty() || c.schedule.days.contains(&now.weekday().num_days_from_monday());
                    let mins_now = now.hour() * 60 + now.minute();
                    let mins_a = a.hour() * 60 + a.minute();
                    if day_ok && mins_now >= mins_a && mins_now < mins_a + 5 && no_busy_jobs(&st) {
                        let wake = wake_time(&c.schedule.to, now);
                        tracing::warn!("extinction programmée, réveil à {wake}");
                        let _ = cmd::run("rtcwake", &["-m", "no", "-t", &wake.timestamp().to_string()]).await;
                        let _ = cmd::run("systemctl", &["poweroff"]).await;
                    }
                }
            }
        }
    });
}

fn no_busy_jobs(st: &AppState) -> bool {
    !st.jobs.list().iter().any(|j| j.status == "running")
}

fn wake_time(to: &str, now: chrono::DateTime<Local>) -> chrono::DateTime<Local> {
    let t = NaiveTime::parse_from_str(to, "%H:%M").unwrap_or(NaiveTime::from_hms_opt(7, 0, 0).unwrap());
    let mut d = now.date_naive().and_time(t).and_local_timezone(Local).single().unwrap_or(now);
    if d <= now {
        d += chrono::Duration::days(1);
    }
    d
}

// ---------------------------------------------------------------- API

async fn get_conf(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mut disks = vec![];
    for d in crate::storage::list_disks(&st).await.unwrap_or_default() {
        let state = if d.rotational { disk_state(&d.path).await } else { "ssd".into() };
        let key = if d.serial.is_empty() { d.name.clone() } else { d.serial.clone() };
        disks.push(json!({ "key": key, "name": d.name, "path": d.path, "model": d.model, "serial": d.serial, "rotational": d.rotational, "system": d.system, "state": state }));
    }
    Ok(Json(json!({ "config": load(&st), "disks": disks, "rtc_wake": std::path::Path::new("/sys/class/rtc/rtc0/wakealarm").exists() })))
}

async fn put_conf(_a: AdminUser, State(st): State<AppState>, Json(c): Json<PowerConf>) -> ApiResult<Json<Value>> {
    for w in [&c.night, &c.schedule] {
        if NaiveTime::parse_from_str(&w.from, "%H:%M").is_err() || NaiveTime::parse_from_str(&w.to, "%H:%M").is_err() || w.days.iter().any(|d| *d > 6) {
            return Err(ApiError::bad("horaires invalides (HH:MM)"));
        }
    }
    if c.spindown.values().chain(std::iter::once(&c.default_spindown)).any(|m| *m > 330) {
        return Err(ApiError::bad("veille : 330 minutes maximum"));
    }
    db::set_setting(&st.db(), "power", &serde_json::to_string(&c)?)?;
    apply(&st).await;
    Ok(Json(json!({ "ok": true })))
}

async fn sleep_now(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let d = crate::storage::list_disks(&st).await?.into_iter().find(|d| d.name == name).ok_or_else(|| ApiError::not_found("disque introuvable"))?;
    if d.system {
        return Err(ApiError::bad("le disque système ne peut pas être mis en veille"));
    }
    cmd::run("sync", &[]).await?;
    cmd::run("hdparm", &["-y", &d.path]).await?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/power", get(get_conf).put(put_conf))
        .route("/power/disks/:name/sleep", post(sleep_now))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values() {
        assert_eq!(hdparm_value(10), 120);
        assert_eq!(hdparm_value(30), 241);
        assert_eq!(hdparm_value(60), 242);
        assert_eq!(hdparm_value(330), 251);
    }
}
