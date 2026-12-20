//! Tests de débit.
//! - Internet : du NAS vers les serveurs de Cloudflare (speed.cloudflare.com, le plus proche est choisi
//!   automatiquement) : latence, gigue, débit descendant et montant, 4 connexions en parallèle.
//! - Réseau local : entre votre appareil (navigateur, téléphone) et le NAS, comme OpenSpeedTest.

use crate::{
    auth::{AdminUser, AuthUser},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    body::{Body, Bytes},
    extract::{Query, State},
    http::header,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, Instant};

const CF: &str = "https://speed.cloudflare.com";
const STREAMS: usize = 4;
const PHASE_SECS: u64 = 10;

fn state() -> &'static Mutex<Value> {
    static S: OnceLock<Mutex<Value>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(json!({ "running": false, "phase": "idle" })))
}

fn set(k: &str, v: Value) {
    if let Ok(mut s) = state().lock() {
        s[k] = v;
    }
}

/// 1 Mo de données pseudo-aléatoires (incompressibles), réutilisé pour tous les envois.
fn chunk() -> &'static Bytes {
    static C: OnceLock<Bytes> = OnceLock::new();
    C.get_or_init(|| {
        let mut x: u64 = 0x9E3779B97F4A7C15;
        let mut v = Vec::with_capacity(1 << 20);
        for _ in 0..(1 << 17) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            v.extend_from_slice(&x.to_le_bytes());
        }
        Bytes::from(v)
    })
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent("nasbyoni-speedtest").timeout(Duration::from_secs(30)).build().unwrap()
}

async fn measure_latency(c: &reqwest::Client) -> anyhow::Result<(f64, f64)> {
    let mut v = vec![];
    for _ in 0..10 {
        let t = Instant::now();
        c.get(format!("{CF}/__down?bytes=0")).send().await?.bytes().await?;
        v.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    // la première requête ouvre la connexion TLS : on l'ignore
    v.remove(0);
    let jitter = v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (v.len() - 1) as f64;
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Ok((v[v.len() / 2], jitter))
}

/// Mesure en continu pendant PHASE_SECS ; `live` reçoit le débit des 2 dernières secondes.
async fn run_phase(c: reqwest::Client, upload: bool) -> f64 {
    let total = Arc::new(AtomicU64::new(0));
    let stop = Instant::now() + Duration::from_secs(PHASE_SECS);
    let mut tasks = vec![];
    for _ in 0..STREAMS {
        let c = c.clone();
        let total = total.clone();
        tasks.push(tokio::spawn(async move {
            while Instant::now() < stop {
                if upload {
                    // 4 Mo par requête, comptés une fois envoyés
                    let body: Vec<Bytes> = (0..4).map(|_| chunk().clone()).collect();
                    let stream = futures::stream::iter(body.into_iter().map(Ok::<_, std::io::Error>));
                    match c.post(format!("{CF}/__up")).body(reqwest::Body::wrap_stream(stream)).send().await {
                        Ok(_) => { total.fetch_add(4 << 20, Ordering::Relaxed); }
                        Err(_) => break,
                    }
                } else {
                    let Ok(r) = c.get(format!("{CF}/__down?bytes=50000000")).send().await else { break };
                    let mut s = r.bytes_stream();
                    while let Some(Ok(b)) = s.next().await {
                        total.fetch_add(b.len() as u64, Ordering::Relaxed);
                        if Instant::now() >= stop {
                            break;
                        }
                    }
                }
            }
        }));
    }
    let start = Instant::now();
    let mut hist: Vec<(Instant, u64)> = vec![(start, 0)];
    while Instant::now() < stop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let now = Instant::now();
        let b = total.load(Ordering::Relaxed);
        hist.push((now, b));
        let old = hist.iter().rev().find(|(t, _)| now.duration_since(*t) >= Duration::from_secs(2)).copied().unwrap_or(hist[0]);
        let dt = now.duration_since(old.0).as_secs_f64().max(0.25);
        set("live_bps", json!(((b - old.1) as f64 * 8.0 / dt) as u64));
        set("progress", json!((start.elapsed().as_secs_f64() / PHASE_SECS as f64).min(1.0)));
    }
    for t in tasks {
        t.abort();
    }
    // on écarte la 1re seconde (montée en débit des connexions)
    let b1 = hist.iter().find(|(t, _)| t.duration_since(start) >= Duration::from_secs(1)).map(|x| x.1).unwrap_or(0);
    let bytes = total.load(Ordering::Relaxed).saturating_sub(b1);
    bytes as f64 * 8.0 / (start.elapsed().as_secs_f64() - 1.0).max(1.0)
}

async fn run_internet(st: AppState) {
    let c = client();
    let res: anyhow::Result<Value> = async {
        set("phase", json!("ping"));
        let meta: Value = c.get(format!("{CF}/meta")).send().await?.json().await.unwrap_or(json!({}));
        set("server", json!(format!("Cloudflare {} ({})", meta["colo"].as_str().unwrap_or("?"), meta["city"].as_str().unwrap_or(""))));
        set("isp", meta["asOrganization"].clone());
        set("ip", meta["clientIp"].clone());
        let (ping, jitter) = measure_latency(&c).await?;
        set("ping_ms", json!(ping));
        set("jitter_ms", json!(jitter));
        set("phase", json!("download"));
        let down = run_phase(c.clone(), false).await;
        set("down_bps", json!(down as u64));
        set("phase", json!("upload"));
        let up = run_phase(c.clone(), true).await;
        set("up_bps", json!(up as u64));
        Ok(json!({ "at": chrono::Utc::now().timestamp(), "ping_ms": ping, "jitter_ms": jitter, "down_bps": down as u64, "up_bps": up as u64,
            "server": state().lock().unwrap()["server"].clone(), "isp": meta["asOrganization"] }))
    }.await;
    match res {
        Ok(r) => {
            let mut h: Vec<Value> = db::get_setting(&st.db(), "speedtest_history").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            h.insert(0, r);
            h.truncate(30);
            let _ = db::set_setting(&st.db(), "speedtest_history", &serde_json::to_string(&h).unwrap_or_default());
            set("phase", json!("done"));
        }
        Err(e) => {
            set("phase", json!("error"));
            set("error", json!(format!("test impossible : {e} (le NAS a-t-il accès à Internet ?)")));
        }
    }
    set("live_bps", json!(0));
    set("running", json!(false));
}

async fn start_internet(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    {
        let mut s = state().lock().unwrap();
        if s["running"] == true {
            return Err(ApiError::bad("un test est déjà en cours"));
        }
        *s = json!({ "running": true, "phase": "ping", "started_at": chrono::Utc::now().timestamp() });
    }
    tokio::spawn(run_internet(st));
    Ok(Json(json!({ "ok": true })))
}

async fn get_internet(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let cur = state().lock().unwrap().clone();
    let h: Value = db::get_setting(&st.db(), "speedtest_history").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!([]));
    Ok(Json(json!({ "current": cur, "history": h })))
}

// ---------------------------------------------------------------- réseau local (navigateur ↔ NAS)

#[derive(Deserialize)]
struct DownQ {
    #[serde(default)]
    mb: u64,
}

async fn lan_download(_u: AuthUser, Query(q): Query<DownQ>) -> Response {
    let mb = q.mb.clamp(1, 4096);
    let stream = futures::stream::iter((0..mb).map(|_| Ok::<_, std::io::Error>(chunk().clone())));
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, mb << 20)
        .header(header::CACHE_CONTROL, "no-store")
        .header("Content-Encoding", "identity")
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn lan_upload(_u: AuthUser, body: Body) -> ApiResult<Json<Value>> {
    let t = Instant::now();
    let mut n: u64 = 0;
    let mut s = body.into_data_stream();
    while let Some(c) = s.next().await {
        let c = c.map_err(|e| ApiError::bad(e.to_string()))?;
        n += c.len() as u64;
        if n > (4u64 << 30) {
            break;
        }
    }
    Ok(Json(json!({ "bytes": n, "ms": t.elapsed().as_millis() as u64 })))
}

async fn lan_ping(_u: AuthUser) -> Json<Value> {
    Json(json!({ "t": chrono::Utc::now().timestamp_millis() }))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/speedtest/internet", get(get_internet).post(start_internet))
        .route("/speedtest/lan/download", get(lan_download))
        .route("/speedtest/lan/upload", post(lan_upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/speedtest/lan/ping", get(lan_ping))
}
