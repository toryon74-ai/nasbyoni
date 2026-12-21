//! Gestion Docker « comme Portainer » : modifier un conteneur ou une application (variables, dossiers,
//! ports, périphériques, réseau, limites…), en créer un, le mettre à jour, ouvrir une console dedans.
//!
//! - Application installée (compose) : on modifie le fichier docker-compose.yml en gardant tout ce que
//!   le formulaire ne connaît pas, puis on redéploie.
//! - Conteneur seul : on le recrée avec la nouvelle configuration. L'ancien est gardé sous un autre nom
//!   jusqu'à ce que le nouveau démarre ; en cas d'échec, l'ancien est remis en route.

use crate::{
    auth::AdminUser,
    cmd::{self, safe_name},
    docker::{app_compose, install_compose, AppMeta},
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{ws::WebSocketUpgrade, Path, Query, State},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use serde_yaml::{Mapping, Value as Y};

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct KV {
    pub key: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Port {
    /// port de l'hôte (vide = aucun port publié)
    #[serde(default)]
    pub host: String,
    pub container: String,
    #[serde(default = "tcp")]
    pub protocol: String,
    /// adresse d'écoute (vide = toutes)
    #[serde(default)]
    pub ip: String,
}
fn tcp() -> String { "tcp".into() }

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Mount {
    /// dossier du NAS ou nom de volume Docker
    pub host: String,
    pub container: String,
    #[serde(default)]
    pub ro: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Spec {
    pub image: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub env: Vec<KV>,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub volumes: Vec<Mount>,
    /// /dev/dri, /dev/ttyUSB0:/dev/ttyUSB0…
    #[serde(default)]
    pub devices: Vec<String>,
    #[serde(default)]
    pub restart: String,
    /// bridge, host, none, ou nom d'un réseau Docker
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub privileged: bool,
    #[serde(default)]
    pub cap_add: Vec<String>,
    /// limite mémoire en Mo (0 = aucune)
    #[serde(default)]
    pub memory_mb: u64,
    /// limite de processeurs (0 = aucune)
    #[serde(default)]
    pub cpus: f64,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub labels: Vec<KV>,
    /// donner accès à toutes les cartes graphiques NVIDIA
    #[serde(default)]
    pub gpus: bool,
    #[serde(default)]
    pub user: String,
}

// ---------------------------------------------------------------- validation

fn bad(s: impl Into<String>) -> ApiError {
    ApiError::bad(s.into())
}

fn check_spec(s: &mut Spec) -> ApiResult<()> {
    s.image = s.image.trim().to_string();
    if s.image.is_empty() || s.image.starts_with('-') || !s.image.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/@".contains(c)) {
        return Err(bad("image invalide"));
    }
    if !s.name.is_empty() {
        s.name = safe_name(&s.name)?;
    }
    if s.restart.is_empty() {
        s.restart = "unless-stopped".into();
    }
    if !["no", "always", "unless-stopped", "on-failure"].contains(&s.restart.as_str()) {
        return Err(bad("politique de redémarrage inconnue"));
    }
    if !s.network.is_empty() && (s.network.starts_with('-') || !s.network.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))) {
        return Err(bad("réseau invalide"));
    }
    s.env.retain(|e| !e.key.trim().is_empty());
    for e in &mut s.env {
        e.key = e.key.trim().to_string();
        if e.key.contains('=') || e.key.contains(char::is_whitespace) {
            return Err(bad(format!("nom de variable invalide : {}", e.key)));
        }
    }
    s.ports.retain(|p| !p.container.trim().is_empty());
    for p in &mut s.ports {
        p.host = p.host.trim().to_string();
        p.container = p.container.trim().to_string();
        let ok = |x: &str| x.is_empty() || x.chars().all(|c| c.is_ascii_digit() || c == '-');
        if !ok(&p.host) || !ok(&p.container) {
            return Err(bad(format!("port invalide : {}", p.container)));
        }
        if p.protocol != "udp" && p.protocol != "sctp" {
            p.protocol = "tcp".into();
        }
        if !p.ip.is_empty() && p.ip.parse::<std::net::IpAddr>().is_err() {
            return Err(bad("adresse d'écoute invalide"));
        }
    }
    s.volumes.retain(|v| !v.host.trim().is_empty() && !v.container.trim().is_empty());
    for v in &mut s.volumes {
        v.host = v.host.trim().to_string();
        v.container = v.container.trim().to_string();
        if v.host.contains(':') || v.container.contains(':') || !v.container.starts_with('/') {
            return Err(bad(format!("dossier invalide : {} → {}", v.host, v.container)));
        }
    }
    s.devices.retain(|d| !d.trim().is_empty());
    for d in &s.devices {
        if !d.trim().starts_with("/dev/") {
            return Err(bad(format!("périphérique invalide : {d} (doit commencer par /dev/)")));
        }
    }
    s.cap_add.retain(|c| !c.trim().is_empty());
    for c in &mut s.cap_add {
        *c = c.trim().to_uppercase();
        if !c.chars().all(|x| x.is_ascii_uppercase() || x == '_') {
            return Err(bad(format!("capacité invalide : {c}")));
        }
    }
    s.labels.retain(|l| !l.key.trim().is_empty());
    if !s.hostname.is_empty() && !s.hostname.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) {
        return Err(bad("nom d'hôte invalide"));
    }
    if !s.user.is_empty() && !s.user.chars().all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c)) {
        return Err(bad("utilisateur invalide (ex. 1000:1000)"));
    }
    if s.cpus < 0.0 || s.cpus > 1024.0 {
        return Err(bad("limite de processeurs invalide"));
    }
    Ok(())
}

/// Découpe une commande en arguments en respectant les guillemets.
fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q: Option<char> = None;
    let mut started = false;
    for c in s.chars() {
        match (q, c) {
            (Some(x), c) if c == x => q = None,
            (Some(_), c) => cur.push(c),
            (None, '"') | (None, '\'') => { q = Some(c); started = true; }
            (None, c) if c.is_whitespace() => {
                if started || !cur.is_empty() { out.push(std::mem::take(&mut cur)); started = false; }
            }
            (None, c) => { cur.push(c); started = true; }
        }
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Arguments de `docker run` pour une configuration.
fn run_args(s: &Spec) -> Vec<String> {
    let mut a: Vec<String> = vec!["run".into(), "-d".into()];
    if !s.name.is_empty() {
        a.extend(["--name".into(), s.name.clone()]);
    }
    a.extend(["--restart".into(), s.restart.clone()]);
    for e in &s.env {
        a.extend(["-e".into(), format!("{}={}", e.key, e.value)]);
    }
    for p in &s.ports {
        if p.host.is_empty() {
            a.extend(["--expose".into(), format!("{}/{}", p.container, p.protocol)]);
        } else if p.ip.is_empty() {
            a.extend(["-p".into(), format!("{}:{}/{}", p.host, p.container, p.protocol)]);
        } else {
            a.extend(["-p".into(), format!("{}:{}:{}/{}", p.ip, p.host, p.container, p.protocol)]);
        }
    }
    for v in &s.volumes {
        a.extend(["-v".into(), format!("{}:{}{}", v.host, v.container, if v.ro { ":ro" } else { "" })]);
    }
    for d in &s.devices {
        a.extend(["--device".into(), d.trim().to_string()]);
    }
    if !s.network.is_empty() {
        a.extend(["--network".into(), s.network.clone()]);
    }
    if s.privileged {
        a.push("--privileged".into());
    }
    for c in &s.cap_add {
        a.extend(["--cap-add".into(), c.clone()]);
    }
    if s.memory_mb > 0 {
        a.extend(["--memory".into(), format!("{}m", s.memory_mb)]);
    }
    if s.cpus > 0.0 {
        a.extend(["--cpus".into(), format!("{}", s.cpus)]);
    }
    if !s.hostname.is_empty() {
        a.extend(["--hostname".into(), s.hostname.clone()]);
    }
    for l in &s.labels {
        a.extend(["--label".into(), format!("{}={}", l.key, l.value)]);
    }
    if s.gpus {
        a.extend(["--gpus".into(), "all".into()]);
    }
    if !s.user.is_empty() {
        a.extend(["--user".into(), s.user.clone()]);
    }
    a.push(s.image.clone());
    a.extend(split_args(&s.command));
    a
}

// ---------------------------------------------------------------- conteneur existant → configuration

fn spec_from_inspect(v: &Value) -> Spec {
    let cfg = &v["Config"];
    let hc = &v["HostConfig"];
    let strs = |x: &Value| x.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
    // variables : on enlève celles qui viennent de l'image (PATH…) seulement si elles sont identiques
    let env: Vec<KV> = strs(&cfg["Env"]).into_iter().filter_map(|e| e.split_once('=').map(|(k, v)| KV { key: k.into(), value: v.into() }))
        .filter(|kv| kv.key != "PATH").collect();
    let mut ports = vec![];
    if let Some(m) = hc["PortBindings"].as_object() {
        for (k, binds) in m {
            let (c, proto) = k.split_once('/').unwrap_or((k, "tcp"));
            for b in binds.as_array().cloned().unwrap_or_default() {
                let ip = b["HostIp"].as_str().unwrap_or("");
                ports.push(Port { host: b["HostPort"].as_str().unwrap_or("").into(), container: c.into(), protocol: proto.into(),
                    ip: if ip == "0.0.0.0" || ip == "::" { String::new() } else { ip.into() } });
            }
        }
    }
    ports.sort_by(|a, b| a.container.cmp(&b.container));
    ports.dedup_by(|a, b| a.host == b.host && a.container == b.container && a.protocol == b.protocol);
    let mut volumes = vec![];
    for m in v["Mounts"].as_array().cloned().unwrap_or_default() {
        let host = if m["Type"] == "volume" { m["Name"].as_str().unwrap_or("") } else { m["Source"].as_str().unwrap_or("") };
        if host.is_empty() || m["Type"] == "tmpfs" {
            continue;
        }
        // volume anonyme créé par l'image : pas besoin de le reprendre
        if m["Type"] == "volume" && host.len() == 64 && host.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        volumes.push(Mount { host: host.into(), container: m["Destination"].as_str().unwrap_or("").into(), ro: m["RW"] == false });
    }
    let devices: Vec<String> = hc["Devices"].as_array().cloned().unwrap_or_default().iter().map(|d| {
        let h = d["PathOnHost"].as_str().unwrap_or("");
        let c = d["PathInContainer"].as_str().unwrap_or("");
        if h == c { h.to_string() } else { format!("{h}:{c}") }
    }).collect();
    let labels: Vec<KV> = cfg["Labels"].as_object().map(|m| m.iter()
        .filter(|(k, _)| !k.starts_with("com.docker.") && !k.starts_with("org.opencontainers."))
        .map(|(k, v)| KV { key: k.clone(), value: v.as_str().unwrap_or("").into() }).collect()).unwrap_or_default();
    let cmd = strs(&cfg["Cmd"]).iter().map(|a| if a.contains(char::is_whitespace) || a.is_empty() { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
    let net = hc["NetworkMode"].as_str().unwrap_or("").to_string();
    Spec {
        image: cfg["Image"].as_str().unwrap_or("").into(),
        name: v["Name"].as_str().unwrap_or("").trim_start_matches('/').into(),
        env, ports, volumes, devices, labels,
        restart: match hc["RestartPolicy"]["Name"].as_str().unwrap_or("") { "" => "no".into(), x => x.into() },
        network: if net == "default" { "bridge".into() } else { net },
        privileged: hc["Privileged"].as_bool().unwrap_or(false),
        cap_add: strs(&hc["CapAdd"]),
        memory_mb: hc["Memory"].as_u64().unwrap_or(0) / 1024 / 1024,
        cpus: hc["NanoCpus"].as_f64().unwrap_or(0.0) / 1e9,
        command: cmd,
        hostname: { let h = cfg["Hostname"].as_str().unwrap_or(""); if v["Id"].as_str().map(|i| i.starts_with(h)).unwrap_or(false) { String::new() } else { h.into() } },
        gpus: hc["DeviceRequests"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        user: cfg["User"].as_str().unwrap_or("").into(),
    }
}

async fn inspect(id: &str) -> ApiResult<Value> {
    let out = cmd::run("docker", &["inspect", id]).await?;
    let v: Value = serde_json::from_str(&out)?;
    v.get(0).cloned().ok_or_else(|| ApiError::not_found("conteneur introuvable"))
}

fn safe_id(s: &str) -> ApiResult<&str> {
    if !s.is_empty() && s.len() <= 128 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        Ok(s)
    } else {
        Err(bad("identifiant invalide"))
    }
}

async fn get_spec(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = inspect(safe_id(&id)?).await?;
    let project = v["Config"]["Labels"]["com.docker.compose.project"].as_str().map(String::from);
    // conteneur d'une application installée : on modifie l'application (son compose), pas le conteneur
    let app = project.as_ref().filter(|p| std::path::Path::new(&app_compose(&st, p)).exists()).cloned();
    Ok(Json(json!({ "spec": spec_from_inspect(&v), "app": app, "compose_project": project, "state": v["State"]["Status"] })))
}

/// Recrée le conteneur avec la nouvelle configuration (l'ancien est remis en route en cas d'échec).
async fn recreate(st: &AppState, old_id: Option<String>, mut s: Spec, pull: bool) -> anyhow::Result<String> {
    if pull {
        cmd::run("docker", &["pull", &s.image]).await?;
    }
    let Some(old) = old_id else {
        let id = cmd::run_owned("docker", &run_args(&s)).await?;
        return Ok(format!("Conteneur {} créé", if s.name.is_empty() { id.trim()[..12.min(id.trim().len())].to_string() } else { s.name.clone() }));
    };
    let v = inspect(&old).await.map_err(|e| anyhow::anyhow!(e.message))?;
    let old_name = v["Name"].as_str().unwrap_or("").trim_start_matches('/').to_string();
    if s.name.is_empty() {
        s.name = old_name.clone();
    }
    let was_running = v["State"]["Running"].as_bool().unwrap_or(false);
    let backup = format!("{old_name}-ancien-{}", chrono::Utc::now().timestamp());
    let _ = cmd::run("docker", &["stop", "-t", "20", &old]).await;
    cmd::run("docker", &["rename", &old, &backup]).await?;
    match cmd::run_owned("docker", &run_args(&s)).await {
        Ok(_) => {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let state = cmd::run("docker", &["inspect", "-f", "{{.State.Running}}", &s.name]).await.unwrap_or_default();
            if state.trim() != "true" {
                let logs = cmd::try_run("docker", &["logs", "--tail", "15", &s.name]).await;
                let _ = cmd::run("docker", &["rm", "-f", &s.name]).await;
                let _ = cmd::run("docker", &["rename", &backup, &old_name]).await;
                if was_running { let _ = cmd::run("docker", &["start", &old_name]).await; }
                anyhow::bail!("le nouveau conteneur s'arrête aussitôt, l'ancien a été remis en route :\n{}{}", logs.1, logs.2);
            }
            let _ = cmd::run("docker", &["rm", "-f", &backup]).await;
            let _ = st;
            Ok(format!("Conteneur {} recréé avec la nouvelle configuration", s.name))
        }
        Err(e) => {
            let _ = cmd::run("docker", &["rename", &backup, &old_name]).await;
            if was_running { let _ = cmd::run("docker", &["start", &old_name]).await; }
            Err(anyhow::anyhow!("création impossible, l'ancien conteneur a été remis en route : {e}"))
        }
    }
}

#[derive(Deserialize)]
struct SpecBody {
    spec: Spec,
    #[serde(default)]
    pull: bool,
}

async fn put_spec(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(mut b): Json<SpecBody>) -> ApiResult<Json<Value>> {
    let id = safe_id(&id)?.to_string();
    check_spec(&mut b.spec)?;
    let st2 = st.clone();
    let job = st.jobs.spawn("docker", &format!("Modification du conteneur {}", if b.spec.name.is_empty() { &id } else { &b.spec.name }), move |_j, _jid| async move {
        recreate(&st2, Some(id), b.spec, b.pull).await
    });
    Ok(Json(json!({ "job": job })))
}

async fn create(_a: AdminUser, State(st): State<AppState>, Json(mut b): Json<SpecBody>) -> ApiResult<Json<Value>> {
    check_spec(&mut b.spec)?;
    let st2 = st.clone();
    let job = st.jobs.spawn("docker", &format!("Création du conteneur {}", b.spec.image), move |_j, _jid| async move {
        recreate(&st2, None, b.spec, true).await
    });
    Ok(Json(json!({ "job": job })))
}

/// Télécharge la dernière image et recrée le conteneur à l'identique.
async fn update_container(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = safe_id(&id)?.to_string();
    let v = inspect(&id).await?;
    let spec = spec_from_inspect(&v);
    let st2 = st.clone();
    let job = st.jobs.spawn("docker", &format!("Mise à jour de {}", spec.name), move |_j, _jid| async move {
        let before = cmd::run("docker", &["image", "inspect", "-f", "{{.Id}}", &spec.image]).await.unwrap_or_default();
        cmd::run("docker", &["pull", &spec.image]).await?;
        let after = cmd::run("docker", &["image", "inspect", "-f", "{{.Id}}", &spec.image]).await.unwrap_or_default();
        if before.trim() == after.trim() {
            return Ok(format!("{} est déjà à jour", spec.name));
        }
        recreate(&st2, Some(id), spec, false).await
    });
    Ok(Json(json!({ "job": job })))
}

async fn top(_a: AdminUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let (_, out, err) = cmd::try_run("docker", &["top", safe_id(&id)?, "-eo", "pid,user,pcpu,pmem,etime,args"]).await;
    let mut lines = out.lines();
    let head: Vec<String> = lines.next().unwrap_or("").split_whitespace().map(String::from).collect();
    let rows: Vec<Vec<String>> = lines.map(|l| {
        let mut p: Vec<String> = l.split_whitespace().take(head.len().saturating_sub(1)).map(String::from).collect();
        let rest = l.split_whitespace().skip(head.len().saturating_sub(1)).collect::<Vec<_>>().join(" ");
        p.push(rest);
        p
    }).collect();
    Ok(Json(json!({ "head": head, "rows": rows, "error": if rows.is_empty() { err } else { String::new() } })))
}

#[derive(Deserialize)]
struct ExecQ {
    #[serde(default)]
    shell: String,
    #[serde(default)]
    user: String,
}

/// Console dans le conteneur (bash si présent, sinon sh).
async fn exec(_a: AdminUser, Path(id): Path<String>, Query(q): Query<ExecQ>, ws: WebSocketUpgrade) -> Result<Response, ApiError> {
    let id = safe_id(&id)?.to_string();
    let mut args: Vec<String> = vec!["exec".into(), "-it".into()];
    if !q.user.is_empty() {
        if !q.user.chars().all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c)) {
            return Err(bad("utilisateur invalide"));
        }
        args.extend(["-u".into(), q.user.clone()]);
    }
    args.push(id);
    match q.shell.as_str() {
        "bash" | "sh" | "ash" | "zsh" => args.push(format!("/bin/{}", q.shell)),
        _ => args.extend(["sh".into(), "-c".into(), "if command -v bash >/dev/null 2>&1; then exec bash; else exec sh; fi".into()]),
    }
    Ok(ws.on_upgrade(move |s| crate::terminal::handle(s, "docker".into(), args)))
}

async fn info(_a: AdminUser) -> ApiResult<Json<Value>> {
    let i: Value = cmd::run("docker", &["info", "--format", "{{json .}}"]).await.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    let df: Vec<Value> = cmd::run("docker", &["system", "df", "--format", "{{json .}}"]).await.unwrap_or_default()
        .lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    Ok(Json(json!({
        "version": i["ServerVersion"], "containers": i["Containers"], "running": i["ContainersRunning"], "paused": i["ContainersPaused"],
        "stopped": i["ContainersStopped"], "images": i["Images"], "driver": i["Driver"], "cpus": i["NCPU"], "memory": i["MemTotal"],
        "root": i["DockerRootDir"], "df": df,
    })))
}

#[derive(Deserialize)]
struct NewVol {
    name: String,
}

async fn create_volume(_a: AdminUser, Json(v): Json<NewVol>) -> ApiResult<Json<Value>> {
    cmd::run("docker", &["volume", "create", &safe_name(&v.name)?]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn inspect_any(_a: AdminUser, Path((kind, id)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let k = match kind.as_str() { "volumes" => "volume", "networks" => "network", "images" => "image", _ => return Err(bad("type inconnu")) };
    let out = cmd::run("docker", &[k, "inspect", safe_id(&id.replace("sha256:", ""))?]).await?;
    let v: Value = serde_json::from_str(&out)?;
    Ok(Json(v.get(0).cloned().unwrap_or(Value::Null)))
}

#[derive(Deserialize)]
struct NetConn {
    container: String,
    #[serde(default)]
    connect: bool,
}

async fn net_connect(_a: AdminUser, Path(id): Path<String>, Json(n): Json<NetConn>) -> ApiResult<Json<Value>> {
    let net = safe_id(&id)?;
    let c = safe_id(&n.container)?;
    cmd::run("docker", &["network", if n.connect { "connect" } else { "disconnect" }, net, c]).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PruneQ {
    what: String,
}

async fn prune_what(_a: AdminUser, Json(p): Json<PruneQ>) -> ApiResult<Json<Value>> {
    let args: &[&str] = match p.what.as_str() {
        "containers" => &["container", "prune", "-f"],
        "images" => &["image", "prune", "-a", "-f"],
        "volumes" => &["volume", "prune", "-a", "-f"],
        "networks" => &["network", "prune", "-f"],
        "build" => &["builder", "prune", "-a", "-f"],
        _ => return Err(bad("type inconnu")),
    };
    let out = cmd::run("docker", args).await?;
    Ok(Json(json!({ "text": out.lines().last().unwrap_or("").to_string() })))
}

// ---------------------------------------------------------------- applications (docker-compose.yml)

fn ystr(v: &Y) -> String {
    match v {
        Y::String(s) => s.clone(),
        Y::Number(n) => n.to_string(),
        Y::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn kv_list(v: &Y) -> Vec<KV> {
    match v {
        Y::Mapping(m) => m.iter().map(|(k, v)| KV { key: ystr(k), value: ystr(v) }).collect(),
        Y::Sequence(s) => s.iter().map(|x| { let t = ystr(x); match t.split_once('=') { Some((k, v)) => KV { key: k.into(), value: v.into() }, None => KV { key: t, value: String::new() } } }).collect(),
        _ => vec![],
    }
}

fn parse_port(s: &str) -> Port {
    let (main, proto) = s.rsplit_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((s.to_string(), "tcp".into()));
    let parts: Vec<&str> = main.rsplitn(3, ':').collect();
    match parts.len() {
        1 => Port { host: String::new(), container: parts[0].into(), protocol: proto, ip: String::new() },
        2 => Port { host: parts[1].into(), container: parts[0].into(), protocol: proto, ip: String::new() },
        _ => Port { host: parts[1].into(), container: parts[0].into(), protocol: proto, ip: parts[2].trim_matches(|c| c == '[' || c == ']').into() },
    }
}

fn spec_from_service(svc: &Y) -> Spec {
    let g = |k: &str| svc.get(k).cloned().unwrap_or(Y::Null);
    let seq = |k: &str| g(k).as_sequence().cloned().unwrap_or_default();
    let ports = seq("ports").iter().map(|p| match p {
        Y::Mapping(_) => Port { host: ystr(&p["published"]), container: ystr(&p["target"]), protocol: { let x = ystr(&p["protocol"]); if x.is_empty() { "tcp".into() } else { x } }, ip: ystr(&p["host_ip"]) },
        _ => parse_port(&ystr(p)),
    }).collect();
    let volumes = seq("volumes").iter().filter_map(|v| match v {
        Y::Mapping(_) => {
            let src = ystr(&v["source"]);
            if src.is_empty() { None } else { Some(Mount { host: src, container: ystr(&v["target"]), ro: v["read_only"].as_bool().unwrap_or(false) }) }
        }
        _ => {
            let s = ystr(v);
            let p: Vec<&str> = s.splitn(3, ':').collect();
            if p.len() < 2 { None } else { Some(Mount { host: p[0].into(), container: p[1].into(), ro: p.get(2).map(|o| o.split(',').any(|x| x == "ro")).unwrap_or(false) }) }
        }
    }).collect();
    let limits = &svc["deploy"]["resources"]["limits"];
    let mem = { let m = ystr(&g("mem_limit")); if m.is_empty() { ystr(&limits["memory"]) } else { m } };
    let memory_mb = parse_mem(&mem);
    let cpus = { let c = ystr(&g("cpus")); let c = if c.is_empty() { ystr(&limits["cpus"]) } else { c }; c.parse().unwrap_or(0.0) };
    let command = match g("command") {
        Y::Sequence(s) => s.iter().map(|x| { let t = ystr(x); if t.contains(char::is_whitespace) { format!("\"{t}\"") } else { t } }).collect::<Vec<_>>().join(" "),
        v => ystr(&v),
    };
    let gpus = svc["deploy"]["resources"]["reservations"]["devices"].as_sequence().map(|d| !d.is_empty()).unwrap_or(false);
    Spec {
        image: ystr(&g("image")),
        name: ystr(&g("container_name")),
        env: kv_list(&g("environment")),
        ports, volumes,
        devices: seq("devices").iter().map(ystr).filter(|d| !d.is_empty()).collect(),
        restart: ystr(&g("restart")),
        network: ystr(&g("network_mode")),
        privileged: g("privileged").as_bool().unwrap_or(false),
        cap_add: seq("cap_add").iter().map(ystr).collect(),
        memory_mb, cpus, command,
        hostname: ystr(&g("hostname")),
        labels: kv_list(&g("labels")),
        gpus,
        user: ystr(&g("user")),
    }
}

fn parse_mem(m: &str) -> u64 {
    let m = m.trim().to_lowercase();
    if m.is_empty() { return 0; }
    let num: String = m.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let n: f64 = num.parse().unwrap_or(0.0);
    let unit = m[num.len()..].trim_end_matches('b');
    (match unit { "g" => n * 1024.0, "k" => n / 1024.0, "" => n / 1024.0 / 1024.0, _ => n }) as u64
}

fn set_or_remove(m: &mut Mapping, k: &str, v: Option<Y>) {
    let key = Y::String(k.into());
    match v {
        Some(v) => { m.insert(key, v); }
        None => { m.remove(&key); }
    }
}

/// Écrit la configuration dans le service en gardant tout le reste (healthcheck, depends_on, x-…).
fn apply_to_service(svc: &mut Mapping, s: &Spec, orig: &Spec) {
    let st = |x: &str| Y::String(x.to_string());
    set_or_remove(svc, "image", Some(st(&s.image)));
    if s.name != orig.name { set_or_remove(svc, "container_name", (!s.name.is_empty()).then(|| st(&s.name))); }
    if s.env != orig.env {
        let mut m = Mapping::new();
        for e in &s.env { m.insert(st(&e.key), st(&e.value)); }
        set_or_remove(svc, "environment", (!s.env.is_empty()).then_some(Y::Mapping(m)));
    }
    if s.ports != orig.ports {
        let v: Vec<Y> = s.ports.iter().map(|p| st(&if p.host.is_empty() { format!("{}/{}", p.container, p.protocol) }
            else if p.ip.is_empty() { format!("{}:{}/{}", p.host, p.container, p.protocol) } else { format!("{}:{}:{}/{}", p.ip, p.host, p.container, p.protocol) })).collect();
        set_or_remove(svc, "ports", (!v.is_empty()).then_some(Y::Sequence(v)));
    }
    if s.volumes != orig.volumes {
        let v: Vec<Y> = s.volumes.iter().map(|m| st(&format!("{}:{}{}", m.host, m.container, if m.ro { ":ro" } else { "" }))).collect();
        set_or_remove(svc, "volumes", (!v.is_empty()).then_some(Y::Sequence(v)));
    }
    if s.devices != orig.devices { set_or_remove(svc, "devices", (!s.devices.is_empty()).then(|| Y::Sequence(s.devices.iter().map(|d| st(d)).collect()))); }
    if s.restart != orig.restart { set_or_remove(svc, "restart", (!s.restart.is_empty()).then(|| st(&s.restart))); }
    if s.network != orig.network { set_or_remove(svc, "network_mode", (!s.network.is_empty() && s.network != "bridge").then(|| st(&s.network))); }
    if s.privileged != orig.privileged { set_or_remove(svc, "privileged", s.privileged.then_some(Y::Bool(true))); }
    if s.cap_add != orig.cap_add { set_or_remove(svc, "cap_add", (!s.cap_add.is_empty()).then(|| Y::Sequence(s.cap_add.iter().map(|c| st(c)).collect()))); }
    if s.memory_mb != orig.memory_mb {
        if let Some(Y::Mapping(d)) = svc.get_mut(&st("deploy")) {
            if let Some(Y::Mapping(r)) = d.get_mut(&st("resources")) { if let Some(Y::Mapping(l)) = r.get_mut(&st("limits")) { l.remove(&st("memory")); } }
        }
        set_or_remove(svc, "mem_limit", (s.memory_mb > 0).then(|| st(&format!("{}m", s.memory_mb))));
    }
    if (s.cpus - orig.cpus).abs() > f64::EPSILON {
        if let Some(Y::Mapping(d)) = svc.get_mut(&st("deploy")) {
            if let Some(Y::Mapping(r)) = d.get_mut(&st("resources")) { if let Some(Y::Mapping(l)) = r.get_mut(&st("limits")) { l.remove(&st("cpus")); } }
        }
        set_or_remove(svc, "cpus", (s.cpus > 0.0).then(|| Y::Number(serde_yaml::Number::from(s.cpus))));
    }
    if s.command != orig.command {
        set_or_remove(svc, "command", (!s.command.is_empty()).then(|| Y::Sequence(split_args(&s.command).into_iter().map(Y::String).collect())));
    }
    if s.hostname != orig.hostname { set_or_remove(svc, "hostname", (!s.hostname.is_empty()).then(|| st(&s.hostname))); }
    if s.labels != orig.labels {
        let mut m = Mapping::new();
        for l in &s.labels { m.insert(st(&l.key), st(&l.value)); }
        set_or_remove(svc, "labels", (!s.labels.is_empty()).then_some(Y::Mapping(m)));
    }
    if s.user != orig.user { set_or_remove(svc, "user", (!s.user.is_empty()).then(|| st(&s.user))); }
    if s.gpus != orig.gpus {
        let deploy = svc.entry(st("deploy")).or_insert(Y::Mapping(Mapping::new()));
        if let Y::Mapping(d) = deploy {
            let res = d.entry(st("resources")).or_insert(Y::Mapping(Mapping::new()));
            if let Y::Mapping(r) = res {
                if s.gpus {
                    let dev: Y = serde_yaml::from_str("- driver: nvidia\n  count: all\n  capabilities: [gpu]").unwrap();
                    let resv = r.entry(st("reservations")).or_insert(Y::Mapping(Mapping::new()));
                    if let Y::Mapping(rv) = resv { rv.insert(st("devices"), dev); }
                } else if let Some(Y::Mapping(rv)) = r.get_mut(&st("reservations")) {
                    rv.remove(&st("devices"));
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct SvcQ {
    #[serde(default)]
    service: String,
}

fn load_compose(st: &AppState, id: &str) -> ApiResult<Y> {
    let y = std::fs::read_to_string(app_compose(st, id)).map_err(|_| ApiError::not_found("application introuvable"))?;
    serde_yaml::from_str(&y).map_err(|e| bad(format!("compose illisible : {e}")))
}

fn pick_service<'a>(doc: &'a Y, want: &str) -> ApiResult<(String, &'a Y)> {
    let services = doc["services"].as_mapping().ok_or_else(|| bad("aucun service dans le compose"))?;
    let (k, v) = if want.is_empty() { services.iter().next() } else { services.iter().find(|(k, _)| ystr(k) == want) }
        .ok_or_else(|| ApiError::not_found("service introuvable"))?;
    Ok((ystr(k), v))
}

async fn get_app_settings(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<SvcQ>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let doc = load_compose(&st, &id)?;
    let names: Vec<String> = doc["services"].as_mapping().map(|m| m.keys().map(ystr).collect()).unwrap_or_default();
    let (svc_name, svc) = pick_service(&doc, &q.service)?;
    let (title, icon, port, scheme, index_path): (String, Option<String>, Option<String>, Option<String>, Option<String>) =
        st.db().query_row("SELECT title,icon,port,scheme,index_path FROM apps WHERE id=?1", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
    let envf = std::fs::read_to_string(format!("{}/.env", crate::docker::app_dir(&st, &id))).unwrap_or_default();
    Ok(Json(json!({
        "services": names, "service": svc_name, "spec": spec_from_service(svc),
        "webui": { "title": title, "icon": icon, "port": port, "scheme": scheme.unwrap_or_else(|| "http".into()), "index_path": index_path.unwrap_or_else(|| "/".into()) },
        "variables": envf.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct WebUi {
    title: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    port: Option<String>,
    #[serde(default)]
    scheme: Option<String>,
    #[serde(default)]
    index_path: Option<String>,
}

#[derive(Deserialize)]
struct AppSettings {
    #[serde(default)]
    service: String,
    spec: Spec,
    webui: WebUi,
    /// télécharger la dernière version de l'image avant de redéployer
    #[serde(default)]
    pull: bool,
}

async fn put_app_settings(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(mut b): Json<AppSettings>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    check_spec(&mut b.spec)?;
    if let Some(p) = &b.webui.port {
        if !p.is_empty() && !p.chars().all(|c| c.is_ascii_digit()) {
            return Err(bad("port de l'interface invalide"));
        }
    }
    let mut doc = load_compose(&st, &id)?;
    let (svc_name, svc) = pick_service(&doc, &b.service)?;
    let orig = spec_from_service(svc);
    if let Some(Y::Mapping(services)) = doc.get_mut("services") {
        if let Some(Y::Mapping(m)) = services.get_mut(Y::String(svc_name.clone())) {
            apply_to_service(m, &b.spec, &orig);
        }
    }
    let yaml = serde_yaml::to_string(&doc).map_err(|e| bad(e.to_string()))?;
    let source: Option<String> = st.db().query_row("SELECT source FROM apps WHERE id=?1", [&id], |r| r.get(0)).ok().flatten();
    let meta = AppMeta {
        title: if b.webui.title.trim().is_empty() { id.clone() } else { b.webui.title.trim().to_string() },
        icon: b.webui.icon.filter(|s| !s.is_empty()),
        port: b.webui.port.filter(|s| !s.is_empty()),
        scheme: Some(if b.webui.scheme.as_deref() == Some("https") { "https".into() } else { "http".into() }),
        index_path: Some(b.webui.index_path.filter(|s| s.starts_with('/')).unwrap_or_else(|| "/".into())),
        source: source.unwrap_or_default(),
    };
    crate::appsnap::before_change(&st, &id, "avant modification des réglages").await;
    // sauvegarde de l'ancienne configuration, restaurée si le redéploiement échoue
    let file = app_compose(&st, &id);
    let backup = format!("{file}.avant");
    let _ = std::fs::copy(&file, &backup);
    let st2 = st.clone();
    let id2 = id.clone();
    let job = st.jobs.spawn("app", &format!("Modification de {}", meta.title), move |_j, _jid| async move {
        if b.pull {
            let dir = crate::docker::app_dir(&st2, &id2);
            std::fs::write(&file, &yaml)?;
            let _ = crate::docker::compose(&["-p", &id2, "-f", &file, "--env-file", &format!("{dir}/.env"), "pull"]).await;
        }
        match install_compose(&st2, &id2, &yaml, meta).await {
            Ok(()) => { let _ = std::fs::remove_file(&backup); Ok(format!("{id2} redéployée avec la nouvelle configuration")) }
            Err(e) => {
                if let Ok(old) = std::fs::read_to_string(&backup) {
                    std::fs::write(&file, &old)?;
                    let dir = crate::docker::app_dir(&st2, &id2);
                    let _ = crate::docker::compose(&["-p", &id2, "-f", &file, "--env-file", &format!("{dir}/.env"), "up", "-d"]).await;
                }
                Err(anyhow::anyhow!("échec, l'ancienne configuration a été remise : {e}"))
            }
        }
    });
    Ok(Json(json!({ "job": job })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/docker/info", get(info))
        .route("/docker/containers/new", post(create))
        .route("/docker/containers/:id/spec", get(get_spec).put(put_spec))
        .route("/docker/containers/:id/update", post(update_container))
        .route("/docker/containers/:id/top", get(top))
        .route("/docker/containers/:id/exec", get(exec))
        .route("/docker/volumes/new", post(create_volume))
        .route("/docker/inspect/:kind/:id", get(inspect_any))
        .route("/docker/networks/:id/connect", post(net_connect))
        .route("/docker/prune/what", post(prune_what))
        .route("/apps/:id/settings", get(get_app_settings).put(put_app_settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compose_roundtrip() {
        let y = "services:\n  web:\n    image: nginx:1.27\n    container_name: web\n    ports:\n      - \"8080:80\"\n      - 127.0.0.1:9000:9000/udp\n    volumes:\n      - /DATA/AppData/web:/usr/share/nginx/html:ro\n    environment:\n      - TZ=Europe/Paris\n    healthcheck:\n      test: [\"CMD\", \"true\"]\n    deploy:\n      resources:\n        limits:\n          memory: 512M\n";
        let mut doc: Y = serde_yaml::from_str(y).unwrap();
        let (_, svc) = pick_service(&doc, "").unwrap();
        let s = spec_from_service(svc);
        assert_eq!(s.ports[0], Port { host: "8080".into(), container: "80".into(), protocol: "tcp".into(), ip: String::new() });
        assert_eq!(s.ports[1].ip, "127.0.0.1");
        assert!(s.volumes[0].ro);
        assert_eq!(s.env[0].key, "TZ");
        assert_eq!(s.memory_mb, 512);
        let mut n = s.clone();
        n.env.push(KV { key: "PUID".into(), value: "1000".into() });
        n.volumes.push(Mount { host: "/DATA/Media".into(), container: "/media".into(), ro: false });
        if let Some(Y::Mapping(sv)) = doc.get_mut("services") {
            if let Some(Y::Mapping(m)) = sv.get_mut(Y::String("web".into())) { apply_to_service(m, &n, &s); }
        }
        let out = serde_yaml::to_string(&doc).unwrap();
        assert!(out.contains("healthcheck") && out.contains("PUID") && out.contains("/DATA/Media:/media"));
        let (_, svc2) = pick_service(&doc, "web").unwrap();
        assert_eq!(spec_from_service(svc2).memory_mb, 512);
    }
    #[test]
    fn args() {
        assert_eq!(split_args(r#"--a "b c" 'd' e"#), vec!["--a", "b c", "d", "e"]);
        let mut s = Spec { image: "nginx".into(), name: "web".into(), ports: vec![Port { host: "80".into(), container: "80".into(), protocol: "tcp".into(), ip: String::new() }], ..Default::default() };
        check_spec(&mut s).unwrap();
        let a = run_args(&s);
        assert!(a.contains(&"80:80/tcp".to_string()) && a.last() == Some(&"nginx".to_string()));
        let mut b = Spec { image: "-x".into(), ..Default::default() };
        assert!(check_spec(&mut b).is_err());
    }
}
