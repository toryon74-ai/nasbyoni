//! Sauvegardes planifiées : dossier → dossier/disque (rsync) ou dossier → cloud (rclone).
//! C'est aussi la façon recommandée de « protéger » des données avec un Google Drive / iCloud :
//! une copie miroir automatique vers le cloud.

use crate::{
    auth::AdminUser,
    cmd,
    db::now,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, post, put},
    Json, Router,
};
use chrono::{Datelike, Timelike};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Schedule {
    /// manual | hourly | daily | weekly
    pub kind: String,
    #[serde(default)]
    pub hour: u32,
    #[serde(default)]
    pub minute: u32,
    /// 0 = lundi … 6 = dimanche
    #[serde(default)]
    pub weekday: u32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Backup {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub source: String,
    pub dest: String,
    /// rsync | rclone
    pub mode: String,
    pub schedule: Schedule,
    #[serde(default)]
    pub delete_extra: bool,
    #[serde(default = "t")]
    pub enabled: bool,
    #[serde(default)]
    pub last_run: Option<i64>,
    #[serde(default)]
    pub last_status: Option<String>,
}
fn t() -> bool { true }

fn load(st: &AppState) -> Vec<Backup> {
    let db = st.db();
    let mut s = match db.prepare("SELECT id,name,source,dest,mode,schedule,delete_extra,enabled,last_run,last_status FROM backups ORDER BY id") {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    s.query_map([], |r| {
        Ok(Backup {
            id: r.get(0)?, name: r.get(1)?, source: r.get(2)?, dest: r.get(3)?, mode: r.get(4)?,
            schedule: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
            delete_extra: r.get::<_, i64>(6)? == 1, enabled: r.get::<_, i64>(7)? == 1,
            last_run: r.get(8)?, last_status: r.get(9)?,
        })
    })
    .map(|it| it.filter_map(|x| x.ok()).collect())
    .unwrap_or_default()
}

fn validate(st: &AppState, b: &Backup) -> ApiResult<()> {
    crate::files::check_path(st, &b.source, true)?;
    match b.mode.as_str() {
        "rsync" => { crate::files::check_path(st, &b.dest, false)?; }
        "rclone" => {
            let (remote, _) = b.dest.split_once(':').ok_or_else(|| ApiError::bad("destination cloud attendue : nom:dossier"))?;
            crate::cmd::safe_name(remote)?;
        }
        _ => return Err(ApiError::bad("mode inconnu")),
    }
    if !["manual", "hourly", "daily", "weekly"].contains(&b.schedule.kind.as_str()) {
        return Err(ApiError::bad("planification inconnue"));
    }
    Ok(())
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Backup>>> {
    Ok(Json(load(&st)))
}

async fn create(_a: AdminUser, State(st): State<AppState>, Json(b): Json<Backup>) -> ApiResult<Json<Value>> {
    validate(&st, &b)?;
    st.db().execute(
        "INSERT INTO backups(name,source,dest,mode,schedule,delete_extra,enabled) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![b.name, b.source, b.dest, b.mode, serde_json::to_string(&b.schedule)?, b.delete_extra as i64, b.enabled as i64],
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn update(_a: AdminUser, State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<Backup>) -> ApiResult<Json<Value>> {
    validate(&st, &b)?;
    st.db().execute(
        "UPDATE backups SET name=?1,source=?2,dest=?3,mode=?4,schedule=?5,delete_extra=?6,enabled=?7 WHERE id=?8",
        params![b.name, b.source, b.dest, b.mode, serde_json::to_string(&b.schedule)?, b.delete_extra as i64, b.enabled as i64, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    st.db().execute("DELETE FROM backups WHERE id=?1", [id])?;
    Ok(Json(json!({ "ok": true })))
}

fn run_backup(st: &AppState, b: Backup) -> String {
    let st2 = st.clone();
    st.jobs.spawn("backup", &format!("Sauvegarde « {} »", b.name), move |_jobs, _jid| async move {
        let src = format!("{}/", b.source.trim_end_matches('/'));
        let r = if b.mode == "rclone" {
            let verb = if b.delete_extra { "sync" } else { "copy" };
            cmd::run("rclone", &[verb, &src, &b.dest, "--config", &st2.cfg.rclone_conf(), "--transfers", "4", "--fast-list"]).await
        } else {
            std::fs::create_dir_all(&b.dest)?;
            let mut args = vec!["-aHAX", "--numeric-ids", "--info=stats1"];
            if b.delete_extra { args.push("--delete"); }
            args.push(&src);
            args.push(&b.dest);
            cmd::run("rsync", &args).await
        };
        let status = match &r { Ok(_) => "ok".to_string(), Err(e) => format!("erreur : {e}") };
        let _ = st2.db().execute("UPDATE backups SET last_run=?1, last_status=?2 WHERE id=?3", params![now(), status, b.id]);
        r.map(|_| "Sauvegarde terminée".into())
    })
}

async fn run_now(_a: AdminUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let b = load(&st).into_iter().find(|b| b.id == id).ok_or_else(|| ApiError::not_found("sauvegarde introuvable"))?;
    Ok(Json(json!({ "job": run_backup(&st, b) })))
}

fn due(b: &Backup, now_l: &chrono::DateTime<chrono::Local>) -> bool {
    if !b.enabled { return false; }
    let recently = b.last_run.map(|t| now() - t < 50 * 60).unwrap_or(false);
    if recently { return false; }
    let s = &b.schedule;
    match s.kind.as_str() {
        "hourly" => now_l.minute() == s.minute,
        "daily" => now_l.hour() == s.hour && now_l.minute() == s.minute,
        "weekly" => now_l.weekday().num_days_from_monday() == s.weekday && now_l.hour() == s.hour && now_l.minute() == s.minute,
        _ => false,
    }
}

pub fn spawn_scheduler(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let n = chrono::Local::now();
            for b in load(&st) {
                if due(&b, &n) {
                    run_backup(&st, b);
                }
            }
        }
    });
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/backups", get(list).post(create))
        .route("/backups/:id", put(update).delete(remove))
        .route("/backups/:id/run", post(run_now))
}
