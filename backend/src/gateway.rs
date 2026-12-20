//! Passerelle des applications : ouvre n'importe quelle app Docker depuis le NAS,
//! sans redirection de port sur la box ni Nginx Proxy Manager.
//!
//!   http://<nas>:8090/app/<id>/...   →   le conteneur <id> (port publié ou IP interne Docker)
//!
//! * Accès réservé aux personnes connectées à nasbyoni (cookie de session) → sinon **401**.
//! * Origine séparée de l'interface (port différent) : une app ne peut pas lire la session du NAS.
//! * Les chemins absolus des apps (/static/…, /api/…, WebSocket) sont routés grâce au Referer
//!   ou, à défaut, au cookie `nb_app` (dernière app ouverte).
//! * Les en-têtes qui empêchent l'affichage dans une fenêtre du NAS (X-Frame-Options,
//!   frame-ancestors) sont retirés, les redirections et cookies sont réécrits.

use crate::{auth, cmd, state::AppState};
use axum::{
    body::Body,
    extract::{
        ws::{Message as AxMsg, WebSocket, WebSocketUpgrade},
        FromRequestParts, Request, State,
    },
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use futures::{SinkExt, StreamExt, TryStreamExt};
use rusqlite::OptionalExtension;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as TMsg};

#[derive(Clone, Debug)]
pub struct Target {
    pub scheme: String,
    pub host: String,
    pub port: u16,
}
impl Target {
    fn origin(&self) -> String {
        format!("{}://{}:{}", self.scheme, self.host, self.port)
    }
}

fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .danger_accept_invalid_certs(true) // apps en https avec certificat auto-signé
            .connect_timeout(Duration::from_secs(5))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .expect("client http")
    })
}

fn cache() -> &'static Mutex<HashMap<String, (Instant, Target)>> {
    static C: OnceLock<Mutex<HashMap<String, (Instant, Target)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Trouve où joindre une application ou un conteneur.
pub async fn resolve(st: &AppState, id: &str) -> Option<Target> {
    if let Some((t, tg)) = cache().lock().unwrap().get(id) {
        if t.elapsed() < Duration::from_secs(20) {
            return Some(tg.clone());
        }
    }
    let row: Option<(Option<String>, Option<String>)> = st
        .db()
        .query_row("SELECT port, scheme FROM apps WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .ok()
        .flatten();
    let app_port: Option<u16> = row.as_ref().and_then(|r| r.0.as_deref()).and_then(|p| p.trim().parse().ok());
    let scheme = row.as_ref().and_then(|r| r.1.clone()).filter(|s| s == "https").unwrap_or_else(|| "http".into());

    // conteneurs de l'app (projet compose) ou conteneur portant ce nom
    let mut ids: Vec<String> = vec![];
    for filter in [format!("label=com.docker.compose.project={id}"), format!("name=^/?{id}$")] {
        if let Ok(out) = cmd::run("docker", &["ps", "-q", "--filter", &filter]).await {
            ids.extend(out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
        }
        if !ids.is_empty() {
            break;
        }
    }
    let mut target: Option<Target> = None;
    if !ids.is_empty() {
        let mut args = vec!["inspect".to_string()];
        args.extend(ids.clone());
        if let Ok(out) = cmd::run_owned("docker", &args).await {
            let list: Vec<Value> = serde_json::from_str(&out).unwrap_or_default();
            // conteneur principal : celui qui porte le nom de l'app, sinon le premier
            let main = list
                .iter()
                .find(|c| c["Name"].as_str().map(|n| n.trim_start_matches('/') == id).unwrap_or(false))
                .or_else(|| list.iter().find(|c| c["Config"]["Labels"]["com.docker.compose.service"].as_str() == Some(id)))
                .or_else(|| list.first());
            if let Some(c) = main {
                target = target_of(c, app_port, &scheme);
            }
        }
    }
    let target = target.or_else(|| app_port.map(|p| Target { scheme: scheme.clone(), host: "127.0.0.1".into(), port: p }))?;
    cache().lock().unwrap().insert(id.to_string(), (Instant::now(), target.clone()));
    Some(target)
}

fn target_of(c: &Value, app_port: Option<u16>, scheme: &str) -> Option<Target> {
    let ns = &c["NetworkSettings"];
    // 1. port publié sur l'hôte
    let mut published: Vec<(u16, u16)> = vec![]; // (port conteneur, port hôte)
    if let Some(ports) = ns["Ports"].as_object() {
        for (k, v) in ports {
            if !k.ends_with("/tcp") {
                continue;
            }
            let cport: u16 = k.trim_end_matches("/tcp").parse().unwrap_or(0);
            for b in v.as_array().cloned().unwrap_or_default() {
                if let Some(hp) = b["HostPort"].as_str().and_then(|p| p.parse().ok()) {
                    published.push((cport, hp));
                }
            }
        }
    }
    let local = |p: u16| Target { scheme: scheme.into(), host: "127.0.0.1".into(), port: p };
    if let Some(ap) = app_port {
        if published.iter().any(|(_, h)| *h == ap) {
            return Some(local(ap));
        }
    }
    let exposed: Vec<u16> = c["Config"]["ExposedPorts"]
        .as_object()
        .map(|m| m.keys().filter(|k| k.ends_with("/tcp")).filter_map(|k| k.trim_end_matches("/tcp").parse().ok()).collect())
        .unwrap_or_default();
    let mode = c["HostConfig"]["NetworkMode"].as_str().unwrap_or("");
    if mode == "host" {
        return app_port.or_else(|| exposed.first().copied()).map(local);
    }
    // 2. IP interne du conteneur (aucun port à publier !)
    let ip = ns["Networks"]
        .as_object()
        .and_then(|m| m.values().find_map(|n| n["IPAddress"].as_str().filter(|s| !s.is_empty()).map(String::from)));
    if let Some(ip) = ip {
        let mut cports = exposed.clone();
        cports.sort();
        let port = app_port
            .filter(|p| cports.contains(p))
            .or_else(|| app_port.and_then(|ap| published.iter().find(|(_, h)| *h == ap).map(|(c, _)| *c)))
            .or_else(|| published.first().map(|(c, _)| *c))
            .or_else(|| [80u16, 8080, 3000, 8000, 5000, 8096, 9000, 443].into_iter().find(|p| cports.contains(p)))
            .or_else(|| cports.first().copied())?;
        let sch = if port == 443 || port == 9443 || port == 8443 { "https" } else { scheme };
        return Some(Target { scheme: sch.into(), host: ip, port });
    }
    published.first().map(|(_, h)| local(*h))
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).find_map(|c| {
        c.split(';').find_map(|kv| kv.trim().strip_prefix(&format!("{name}=")).map(String::from))
    })
}

fn page(status: StatusCode, title: &str, text: &str, nas: &str) -> Response {
    let html = format!(
        r#"<!doctype html><html lang="fr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>body{{margin:0;height:100vh;display:grid;place-items:center;font-family:system-ui,sans-serif;background:#0b1020;color:#eef}}
.c{{text-align:center;max-width:480px;padding:32px;border-radius:20px;background:#ffffff0d;border:1px solid #ffffff1a}}
h1{{margin:0 0 6px;font-size:54px;background:linear-gradient(135deg,#7c5cff,#00c2ff);-webkit-background-clip:text;color:transparent}}
a{{display:inline-block;margin-top:18px;padding:10px 18px;border-radius:10px;background:#7c5cff;color:#fff;text-decoration:none}}</style></head>
<body><div class="c"><h1>{code}</h1><h2>{title}</h2><p>{text}</p><a href="{nas}" target="_top">Ouvrir nasbyoni</a></div></body></html>"#,
        code = status.as_u16()
    );
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], html).into_response()
}

const HOP: &[&str] = &[
    "connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer",
    "transfer-encoding", "upgrade", "host", "content-length",
];

pub fn router(st: AppState) -> Router {
    Router::new().fallback(handle).with_state(st)
}

async fn handle(State(st): State<AppState>, req: Request) -> Response {
    let (mut parts, body) = req.into_parts();
    let host_hdr = parts.headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("nasbyoni.local").to_string();
    let host_only = host_hdr.split(':').next().unwrap_or("nasbyoni.local").to_string();
    let nas_url = format!("http://{host_only}/");
    let path = parts.uri.path().to_string();
    let query = parts.uri.query().map(|q| q.to_string());

    // ---- quelle application ?
    let mut set_app_cookie: Option<String> = None;
    let (id, rest) = if let Some(after) = path.strip_prefix("/app/") {
        let (id, rest) = after.split_once('/').map(|(a, b)| (a.to_string(), format!("/{b}"))).unwrap_or((after.to_string(), String::new()));
        if rest.is_empty() {
            let q = query.as_ref().map(|q| format!("?{q}")).unwrap_or_default();
            return (StatusCode::FOUND, [(header::LOCATION, format!("/app/{id}/{q}"))]).into_response();
        }
        set_app_cookie = Some(id.clone());
        (id, rest)
    } else {
        let from_ref = parts
            .headers
            .get(header::REFERER)
            .and_then(|r| r.to_str().ok())
            .and_then(|r| r.split("/app/").nth(1))
            .and_then(|r| r.split(['/', '?', '#']).next())
            .map(String::from);
        match from_ref.or_else(|| cookie(&parts.headers, "nb_app")) {
            Some(id) => (id, path.clone()),
            None => {
                return page(StatusCode::NOT_FOUND, "Aucune application", "Ouvrez une application depuis le bureau de nasbyoni.", &nas_url)
            }
        }
    };
    if !valid_id(&id) {
        return page(StatusCode::BAD_REQUEST, "Application inconnue", "Nom d'application invalide.", &nas_url);
    }

    // ---- authentification : session nasbyoni obligatoire
    let token = cookie(&parts.headers, "nb_token");
    let Some(user) = token.as_deref().and_then(|t| auth::user_from_token(&st, t)) else {
        return page(StatusCode::UNAUTHORIZED, "Connexion requise", "Connectez-vous à nasbyoni pour accéder à cette application.", &nas_url);
    };
    // droits : app réservée aux admins, ou conteneur hors boutique (toujours réservé aux admins)
    let access: Option<String> = st
        .db()
        .query_row("SELECT access FROM apps WHERE id=?1", [&id], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    let allowed = user.is_admin() || access.as_deref() == Some("users");
    if !allowed {
        return page(StatusCode::FORBIDDEN, "Accès refusé", "Cette application est réservée aux administrateurs du NAS.", &nas_url);
    }

    let Some(target) = resolve(&st, &id).await else {
        return page(StatusCode::BAD_GATEWAY, "Application injoignable", &format!("« {id} » est arrêtée ou n'a pas d'interface web."), &nas_url);
    };
    let prefix = format!("/app/{id}");
    let gw_origin = format!("http://{host_hdr}");
    let upstream_path = format!("{rest}{}", query.map(|q| format!("?{q}")).unwrap_or_default());

    // ---- WebSocket
    let is_ws = parts.headers.get(header::UPGRADE).and_then(|v| v.to_str().ok()).map(|v| v.eq_ignore_ascii_case("websocket")).unwrap_or(false);
    if is_ws {
        let protocols: Vec<String> = parts
            .headers
            .get(header::SEC_WEBSOCKET_PROTOCOL)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
            .unwrap_or_default();
        let fwd_cookie = filtered_cookie(&parts.headers);
        let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &st).await {
            Ok(w) => w,
            Err(e) => return e.into_response(),
        };
        let ws_scheme = if target.scheme == "https" { "wss" } else { "ws" };
        let url = format!("{ws_scheme}://{}:{}{upstream_path}", target.host, target.port);
        let origin = target.origin();
        let protos = protocols.clone();
        return ws.protocols(protocols).on_upgrade(move |sock| ws_bridge(sock, url, origin, fwd_cookie, protos));
    }

    // ---- HTTP
    let url = format!("{}{upstream_path}", target.origin());
    let method = reqwest::Method::from_bytes(parts.method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);
    let mut rb = client().request(method, &url);
    for (k, v) in parts.headers.iter() {
        let name = k.as_str();
        if HOP.contains(&name) || name == "cookie" || name == "origin" || name == "referer" {
            continue;
        }
        rb = rb.header(name, v.as_bytes());
    }
    if let Some(c) = filtered_cookie(&parts.headers) {
        rb = rb.header("cookie", c);
    }
    // les protections CSRF des apps comparent Origin/Referer à leur propre adresse
    if parts.headers.contains_key(header::ORIGIN) {
        rb = rb.header("origin", target.origin());
    }
    if let Some(r) = parts.headers.get(header::REFERER).and_then(|r| r.to_str().ok()) {
        let r = r.replacen(&format!("{gw_origin}{prefix}"), &target.origin(), 1).replacen(&gw_origin, &target.origin(), 1);
        rb = rb.header("referer", r);
    }
    rb = rb
        .header("x-forwarded-host", host_hdr.clone())
        .header("x-forwarded-proto", "http")
        .header("x-forwarded-prefix", prefix.clone());
    let stream = body.into_data_stream().map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
    rb = rb.body(reqwest::Body::wrap_stream(stream));

    let resp = match rb.send().await {
        Ok(r) => r,
        Err(e) => {
            cache().lock().unwrap().remove(&id);
            return page(StatusCode::BAD_GATEWAY, "Application injoignable", &format!("« {id} » ne répond pas ({e})."), &nas_url);
        }
    };

    let mut out = Response::builder().status(resp.status().as_u16());
    let hdrs = out.headers_mut().unwrap();
    for (k, v) in resp.headers().iter() {
        let name = k.as_str();
        if HOP.contains(&name) || name == "x-frame-options" {
            continue;
        }
        let Ok(hn) = HeaderName::from_bytes(name.as_bytes()) else { continue };
        let val = v.to_str().unwrap_or("").to_string();
        let new_val = match name {
            "location" => rewrite_location(&val, &target, &prefix),
            "content-security-policy" => {
                let kept: Vec<&str> = val.split(';').map(str::trim).filter(|d| !d.starts_with("frame-ancestors")).collect();
                kept.join("; ")
            }
            "set-cookie" => rewrite_cookie(&val),
            _ => {
                if let Ok(hv) = HeaderValue::from_bytes(v.as_bytes()) {
                    hdrs.append(hn, hv);
                }
                continue;
            }
        };
        if let Ok(hv) = HeaderValue::from_str(&new_val) {
            hdrs.append(hn, hv);
        }
    }
    if let Some(app) = set_app_cookie {
        if let Ok(hv) = HeaderValue::from_str(&format!("nb_app={app}; Path=/; HttpOnly; SameSite=Lax")) {
            hdrs.append(header::SET_COOKIE, hv);
        }
    }
    let body = Body::from_stream(resp.bytes_stream());
    out.body(body).unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

fn filtered_cookie(h: &HeaderMap) -> Option<String> {
    let all: Vec<String> = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|c| c.split(';').map(|s| s.trim().to_string()).collect::<Vec<_>>())
        .filter(|kv| !kv.starts_with("nb_token=") && !kv.starts_with("nb_app=") && !kv.is_empty())
        .collect();
    if all.is_empty() { None } else { Some(all.join("; ")) }
}

fn rewrite_location(loc: &str, t: &Target, prefix: &str) -> String {
    let mut l = loc.to_string();
    for o in [t.origin(), format!("{}://{}", t.scheme, t.host)] {
        if let Some(r) = l.strip_prefix(&o) {
            l = if r.is_empty() { "/".into() } else { r.to_string() };
            break;
        }
    }
    if l.starts_with('/') && !l.starts_with("//") && !l.starts_with(&format!("{prefix}/")) {
        format!("{prefix}{l}")
    } else {
        l
    }
}

fn rewrite_cookie(c: &str) -> String {
    c.split(';')
        .map(str::trim)
        .filter(|a| {
            let l = a.to_ascii_lowercase();
            !l.starts_with("domain=") && l != "secure" && !l.starts_with("samesite=none")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

async fn ws_bridge(client_ws: WebSocket, url: String, origin: String, cookie: Option<String>, protocols: Vec<String>) {
    let Ok(mut request) = url.as_str().into_client_request() else { return };
    let h = request.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&origin) {
        h.insert("origin", v);
    }
    if let Some(c) = cookie.and_then(|c| HeaderValue::from_str(&c).ok()) {
        h.insert("cookie", c);
    }
    if !protocols.is_empty() {
        if let Ok(v) = HeaderValue::from_str(&protocols.join(", ")) {
            h.insert("sec-websocket-protocol", v);
        }
    }
    // (les WebSocket en wss:// vers une app en HTTPS ne sont pas pris en charge)
    let upstream = tokio_tungstenite::connect_async(request).await;
    let Ok((up, _)) = upstream else { return };
    let (mut up_tx, mut up_rx) = up.split();
    let (mut cl_tx, mut cl_rx) = client_ws.split();
    let a = async {
        while let Some(Ok(m)) = cl_rx.next().await {
            let tm = match m {
                AxMsg::Text(t) => TMsg::Text(t),
                AxMsg::Binary(b) => TMsg::Binary(b),
                AxMsg::Ping(p) => TMsg::Ping(p),
                AxMsg::Pong(p) => TMsg::Pong(p),
                AxMsg::Close(_) => break,
            };
            if up_tx.send(tm).await.is_err() {
                break;
            }
        }
        let _ = up_tx.close().await;
    };
    let b = async {
        while let Some(Ok(m)) = up_rx.next().await {
            let am = match m {
                TMsg::Text(t) => AxMsg::Text(t),
                TMsg::Binary(b) => AxMsg::Binary(b),
                TMsg::Ping(p) => AxMsg::Ping(p),
                TMsg::Pong(p) => AxMsg::Pong(p),
                TMsg::Close(_) => break,
                TMsg::Frame(_) => continue,
            };
            if cl_tx.send(am).await.is_err() {
                break;
            }
        }
        let _ = cl_tx.close().await;
    };
    tokio::select! { _ = a => {}, _ = b => {} }
}

