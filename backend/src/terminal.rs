//! Terminal web (administrateurs uniquement) : un vrai shell root dans le navigateur (xterm.js).
//! Protocole : le client envoie du JSON {"t":"i","d":"..."} (saisie) ou {"t":"r","c":80,"r":24} (taille),
//! le serveur renvoie la sortie brute en binaire.

use crate::{auth::AdminUser, state::AppState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Response,
};
use futures::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::{Read, Write};

pub async fn ws_handler(_a: AdminUser, State(_st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|s| handle(s, "/bin/bash".into(), vec!["-l".into()]))
}

/// Terminal sur n'importe quelle commande (shell de l'hôte, `docker exec` dans un conteneur…).
pub async fn handle(socket: WebSocket, program: String, args: Vec<String>) {
    let pty = native_pty_system();
    let Ok(pair) = pty.openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 }) else { return };
    let mut cmd = CommandBuilder::new(&program);
    for a in &args {
        cmd.arg(a);
    }
    cmd.env("TERM", "xterm-256color");
    if std::path::Path::new("/DATA").is_dir() {
        cmd.cwd("/DATA");
    }
    let Ok(mut child) = pair.slave.spawn_command(cmd) else { return };
    drop(pair.slave);
    let Ok(mut reader) = pair.master.try_clone_reader() else { return };
    let Ok(mut writer) = pair.master.take_writer() else { return };
    let master = std::sync::Arc::new(std::sync::Mutex::new(pair.master));

    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);

    // lecture du PTY dans un thread bloquant
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let out = tokio::spawn(async move {
        while let Some(d) = rx.recv().await {
            if ws_tx.send(Message::Binary(d)).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.close().await;
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        let txt = match msg {
            Message::Text(t) => t,
            Message::Binary(b) => String::from_utf8_lossy(&b).to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue };
        match v["t"].as_str() {
            Some("i") => {
                if let Some(d) = v["d"].as_str() {
                    let _ = writer.write_all(d.as_bytes());
                    let _ = writer.flush();
                }
            }
            Some("r") => {
                let cols = v["c"].as_u64().unwrap_or(80) as u16;
                let rows = v["r"].as_u64().unwrap_or(24) as u16;
                if let Ok(m) = master.lock() {
                    let _ = m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
                }
            }
            _ => {}
        }
    }
    let _ = child.kill();
    out.abort();
}
