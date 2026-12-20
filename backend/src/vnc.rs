//! Pont WebSocket ⇄ VNC pour la console des VM dans le navigateur (noVNC).

use crate::{auth::AdminUser, cmd::safe_name, state::AppState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    response::Response,
};
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub async fn ws_handler(
    _a: AdminUser,
    State(_st): State<AppState>,
    Path(name): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, crate::error::ApiError> {
    let name = safe_name(&name)?;
    let port = crate::vm::vnc_port(&name).await.map_err(|_| crate::error::ApiError::bad("VM éteinte ou sans écran"))?;
    Ok(ws.protocols(["binary"]).on_upgrade(move |socket| bridge(socket, port)))
}

async fn bridge(socket: WebSocket, port: u16) {
    let Ok(tcp) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else { return };
    let (mut rd, mut wr) = tcp.into_split();
    let (mut ws_tx, mut ws_rx) = socket.split();

    let to_ws = tokio::spawn(async move {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if ws_tx.send(Message::Binary(buf[..n].to_vec())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
    while let Some(Ok(msg)) = ws_rx.next().await {
        let data = match msg {
            Message::Binary(b) => b,
            Message::Text(t) => t.into_bytes(),
            Message::Close(_) => break,
            _ => continue,
        };
        if wr.write_all(&data).await.is_err() {
            break;
        }
    }
    to_ws.abort();
}
