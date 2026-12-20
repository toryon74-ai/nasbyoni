//! Tâches longues (téléchargement d'ISO, installation d'app, migration RAID…)
//! affichées dans le centre de notifications de l'interface.

use crate::{auth::AuthUser, error::ApiResult, state::AppState};
use axum::{extract::State, routing::get, Json, Router};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Clone, Serialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// 0..100, ou -1 si inconnu
    pub progress: f32,
    /// running | done | error
    pub status: String,
    pub message: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<HashMap<String, Job>>>);

impl Jobs {
    pub fn start(&self, kind: &str, title: &str) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let job = Job {
            id: id.clone(),
            kind: kind.into(),
            title: title.into(),
            progress: -1.0,
            status: "running".into(),
            message: String::new(),
            started_at: crate::db::now(),
            finished_at: None,
        };
        let mut m = self.0.lock().unwrap();
        // on garde au plus 100 tâches terminées
        if m.len() > 100 {
            let mut done: Vec<(String, i64)> = m
                .values()
                .filter(|j| j.status != "running")
                .map(|j| (j.id.clone(), j.started_at))
                .collect();
            done.sort_by_key(|d| d.1);
            for (k, _) in done.into_iter().take(50) {
                m.remove(&k);
            }
        }
        m.insert(id.clone(), job);
        id
    }
    pub fn progress(&self, id: &str, p: f32, msg: &str) {
        if let Some(j) = self.0.lock().unwrap().get_mut(id) {
            j.progress = p;
            j.message = msg.into();
        }
    }
    pub fn finish(&self, id: &str, result: Result<String, String>) {
        if let Some(j) = self.0.lock().unwrap().get_mut(id) {
            j.finished_at = Some(crate::db::now());
            match result {
                Ok(m) => {
                    j.status = "done".into();
                    j.progress = 100.0;
                    j.message = m;
                }
                Err(e) => {
                    j.status = "error".into();
                    j.message = e;
                }
            }
        }
    }
    pub fn list(&self) -> Vec<Job> {
        let mut v: Vec<Job> = self.0.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        v
    }

    /// Lance une tâche asynchrone suivie dans le centre de notifications.
    pub fn spawn<F, Fut>(&self, kind: &str, title: &str, f: F) -> String
    where
        F: FnOnce(Jobs, String) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<String>> + Send + 'static,
    {
        let id = self.start(kind, title);
        let jobs = self.clone();
        let jid = id.clone();
        tokio::spawn(async move {
            let r = f(jobs.clone(), jid.clone()).await;
            jobs.finish(&jid, r.map_err(|e| format!("{e:#}")));
        });
        id
    }
}

async fn list_jobs(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Job>>> {
    Ok(Json(st.jobs.list()))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/jobs", get(list_jobs))
}

/// Message ponctuel dans le centre de notifications (sans tâche longue).
pub fn notify(st: &AppState, kind: &str, msg: &str) {
    let id = st.jobs.start(kind, msg);
    st.jobs.finish(&id, Ok(msg.to_string()));
}
