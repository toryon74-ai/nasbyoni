use crate::{config::Config, db, jobs::Jobs, system::StatsSnapshot};
use rusqlite::Connection;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Arc<Mutex<Connection>>,
    pub jobs: Jobs,
    pub stats: Arc<Mutex<StatsSnapshot>>,
}

impl AppState {
    pub fn new(cfg: Config) -> anyhow::Result<Self> {
        let conn = db::open(&cfg.db_path())?;
        Ok(Self {
            cfg: Arc::new(cfg),
            db: Arc::new(Mutex::new(conn)),
            jobs: Jobs::default(),
            stats: Arc::new(Mutex::new(StatsSnapshot::default())),
        })
    }

    /// Accès à la base (verrou court, ne jamais garder pendant un .await).
    pub fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }
}
