#![allow(dead_code)]
//! nasbyoni-api : le cerveau du NAS.
//! Sert l'interface web (Vue 3) et expose une API REST + WebSocket.

mod appstore;
mod auth;
mod backup;
mod cloud;
mod cmd;
mod config;
mod db;
mod docker;
mod docker_edit;
mod speedtest;
mod error;
mod files;
mod firewall;
mod gateway;
mod hardware;
mod images;
mod iso;
mod jobs;
mod nasbackup;
mod network;
mod notify;
mod trash;
mod appsnap;
mod cluster;
mod diagnostic;
mod appupdates;
mod weather;
mod links;
mod power;
mod quota;
mod remote;
mod shares;
mod state;
mod storage;
mod system;
mod terminal;
mod update;
mod vm;
mod vm_xml;
mod vm_templates;
mod vnc;

use axum::{extract::DefaultBodyLimit, routing::get, Router};
use std::net::SocketAddr;
use axum::http::{header, HeaderValue};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "nasbyoni_api=info,tower_http=warn".into()),
        )
        .init();

    let cfg = config::Config::from_env();
    cfg.ensure_dirs()?;

    let args: Vec<String> = std::env::args().collect();
    nasbackup::apply_pending_restore(&cfg.state_dir);
    let state = state::AppState::new(cfg.clone())?;

    // Mode "--apply-config" : régénère les fichiers système depuis la base (appelé au boot).
    if args.iter().any(|a| a == "--apply-config") {
        system::apply_all_config(&state).await;
        return Ok(());
    }
    // Mode "--print-firewall" : affiche les règles du pare-feu qui seraient appliquées
    if args.iter().any(|a| a == "--print-firewall") {
        print!("{}", firewall::ruleset(&state).await);
        return Ok(());
    }
    // Mode "--reset-admin" : depuis l'écran du NAS, réinitialise le mot de passe du premier admin.
    if args.iter().any(|a| a == "--reset-admin") {
        use rand::Rng;
        let pw: String = rand::thread_rng()
            .sample_iter(&rand::distributions::Alphanumeric)
            .take(12)
            .map(char::from)
            .collect();
        let row: Option<(i64, String)> = {
            let db = state.db();
            db.query_row("SELECT id, username FROM users WHERE role='admin' ORDER BY id LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .ok()
        };
        match row {
            Some((id, user)) => {
                state.db().execute(
                    "UPDATE users SET password_hash=?1, totp_enabled=0, totp_secret=NULL WHERE id=?2",
                    rusqlite::params![auth::hash_password(&pw)?, id],
                )?;
                state.db().execute("DELETE FROM sessions WHERE user_id=?1", [id])?;
                auth::sync_system_user(&state, &user, Some(&pw)).await;
                println!("{user} {pw}");
            }
            None => println!("aucun administrateur (assistant de configuration pas encore fait)"),
        }
        return Ok(());
    }

    // Au démarrage : on réapplique la configuration (partages, montages, cloud…)
    {
        let st = state.clone();
        tokio::spawn(async move { system::apply_all_config(&st).await });
    }
    // Tâches de fond : sauvegardes planifiées, statistiques
    backup::spawn_scheduler(state.clone());
    system::spawn_stats_sampler(state.clone());
    update::spawn_checker(state.clone());
    power::spawn(state.clone());
    vm::spawn_supervisor(state.clone());
    nasbackup::spawn_scheduler(state.clone());
    images::reset(&state);
    notify::spawn(state.clone());
    trash::spawn(state.clone());
    appstore::spawn(state.clone());
    appupdates::spawn(state.clone());
    appsnap::spawn(state.clone());

    // Passerelle des applications (origine séparée, port 8090)
    {
        let gw = gateway::router(state.clone());
        let addr: SocketAddr = cfg.gateway_listen.parse()?;
        let l = tokio::net::TcpListener::bind(addr).await?;
        tracing::info!("passerelle des applications sur http://{addr}");
        tokio::spawn(async move { let _ = axum::serve(l, gw).await; });
    }

    let api = Router::new()
        .merge(auth::routes())
        .merge(system::routes())
        .merge(hardware::routes())
        .merge(firewall::routes())
        .merge(power::routes())
        .merge(quota::routes())
        .merge(remote::routes())
        .merge(vm_templates::routes())
        .merge(nasbackup::routes())
        .merge(images::routes())
        .merge(docker_edit::routes())
        .merge(speedtest::routes())
        .merge(notify::routes())
        .merge(trash::routes())
        .merge(appsnap::routes())
        .merge(cluster::routes())
        .merge(diagnostic::routes())
        .merge(appupdates::routes())
        .merge(weather::routes())
        .merge(links::routes())
        .merge(update::routes())
        .merge(storage::routes())
        .merge(cloud::routes())
        .merge(files::routes())
        .merge(docker::routes())
        .merge(appstore::routes())
        .merge(vm::routes())
        .merge(iso::routes())
        .merge(network::routes())
        .merge(shares::routes())
        .merge(backup::routes())
        .merge(jobs::routes())
        .route("/terminal", get(terminal::ws_handler))
        .route("/vms/:name/vnc", get(vnc::ws_handler))
        .route("/health", get(|| async { "ok" }));

    let index = format!("{}/index.html", cfg.www_dir);
    let static_files = ServeDir::new(&cfg.www_dir).not_found_service(ServeFile::new(index));

    let app = Router::new()
        .nest("/api", api)
        .fallback_service(static_files)
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        // en-têtes de sécurité : pas d'affichage de l'interface dans un cadre étranger, etc.
        .layer(SetResponseHeaderLayer::if_not_present(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN")))
        .layer(SetResponseHeaderLayer::if_not_present(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(header::REFERRER_POLICY, HeaderValue::from_static("same-origin")))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        ))
        .with_state(state);

    let addr: SocketAddr = cfg.listen.parse()?;
    tracing::info!("nasbyoni-api écoute sur http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}
