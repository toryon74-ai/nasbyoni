//! Gestion Docker : conteneurs, images, volumes, réseaux, journaux, stats,
//! et applications « compose » installées (boutique ou installation personnalisée).

use crate::{
    auth::{AdminUser, AuthUser},
    cmd::{self, safe_name},
    db::now,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn json_lines(s: &str) -> Vec<Value> {
    s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// `docker compose` (plugin) ou `docker-compose` (ancien binaire)
pub async fn compose(args: &[&str]) -> anyhow::Result<String> {
    let (code, _, _) = cmd::try_run("docker", &["compose", "version"]).await;
    if code == 0 {
        let mut a = vec!["compose"];
        a.extend_from_slice(args);
        cmd::run("docker", &a).await
    } else {
        cmd::run("docker-compose", args).await
    }
}

async fn containers(_u: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("docker", &["ps", "-a", "--no-trunc", "--format", "{{json .}}"]).await?;
    Ok(Json(json_lines(&out)))
}

async fn stats(_u: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("docker", &["stats", "--no-stream", "--format", "{{json .}}"]).await?;
    Ok(Json(json_lines(&out)))
}

fn safe_id(s: &str) -> ApiResult<&str> {
    if !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/@".contains(c)) {
        Ok(s)
    } else {
        Err(ApiError::bad("identifiant invalide"))
    }
}

#[derive(Deserialize)]
struct Action {
    action: String,
}

async fn container_action(_a: AdminUser, Path(id): Path<String>, Json(a): Json<Action>) -> ApiResult<Json<Value>> {
    let id = safe_id(&id)?;
    match a.action.as_str() {
        "start" | "stop" | "restart" | "pause" | "unpause" | "kill" => {
            cmd::run("docker", &[&a.action, id]).await?;
        }
        "remove" => {
            cmd::run("docker", &["rm", "-f", id]).await?;
        }
        _ => return Err(ApiError::bad("action inconnue")),
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct LogQ {
    tail: Option<u32>,
}

async fn logs(_a: AdminUser, Path(id): Path<String>, Query(q): Query<LogQ>) -> ApiResult<Json<Value>> {
    let id = safe_id(&id)?;
    let tail = q.tail.unwrap_or(500).to_string();
    let (_, out, err) = cmd::try_run("docker", &["logs", "--timestamps", "--tail", &tail, id]).await;
    Ok(Json(json!({ "text": format!("{out}{err}") })))
}

async fn inspect(_a: AdminUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = safe_id(&id)?;
    let out = cmd::run("docker", &["inspect", id]).await?;
    let v: Value = serde_json::from_str(&out)?;
    Ok(Json(v.get(0).cloned().unwrap_or(Value::Null)))
}

async fn images(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("docker", &["images", "--format", "{{json .}}"]).await?;
    Ok(Json(json_lines(&out)))
}

#[derive(Deserialize)]
struct Pull {
    image: String,
}

async fn pull(_a: AdminUser, State(st): State<AppState>, Json(p): Json<Pull>) -> ApiResult<Json<Value>> {
    let img = safe_id(&p.image)?.to_string();
    let id = st.jobs.spawn("docker", &format!("Téléchargement de {img}"), move |_j, _id| async move {
        cmd::run("docker", &["pull", &img]).await?;
        Ok(format!("{img} téléchargée"))
    });
    Ok(Json(json!({ "job": id })))
}

async fn remove_image(_a: AdminUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    cmd::run("docker", &["rmi", safe_id(&id)?]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn prune(_a: AdminUser) -> ApiResult<Json<Value>> {
    let out = cmd::run("docker", &["system", "prune", "-f"]).await?;
    Ok(Json(json!({ "text": out })))
}

async fn volumes(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("docker", &["volume", "ls", "--format", "{{json .}}"]).await?;
    Ok(Json(json_lines(&out)))
}

async fn remove_volume(_a: AdminUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    cmd::run("docker", &["volume", "rm", safe_id(&id)?]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn networks(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("docker", &["network", "ls", "--format", "{{json .}}"]).await?;
    Ok(Json(json_lines(&out)))
}

#[derive(Deserialize)]
struct NewNet {
    name: String,
    driver: Option<String>,
    subnet: Option<String>,
}

async fn create_network(_a: AdminUser, Json(n): Json<NewNet>) -> ApiResult<Json<Value>> {
    let name = safe_name(&n.name)?;
    let mut args = vec!["network".to_string(), "create".into()];
    if let Some(d) = n.driver.filter(|d| ["bridge", "macvlan", "ipvlan"].contains(&d.as_str())) {
        args.push("--driver".into());
        args.push(d.clone());
        if d == "macvlan" || d == "ipvlan" {
            args.push("-o".into());
            args.push("parent=br0".into());
        }
    }
    if let Some(s) = n.subnet.filter(|s| !s.is_empty()) {
        args.push("--subnet".into());
        args.push(safe_id(&s)?.to_string());
    }
    args.push(name);
    cmd::run_owned("docker", &args).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn remove_network(_a: AdminUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    cmd::run("docker", &["network", "rm", safe_id(&id)?]).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- applications compose

#[derive(Serialize)]
pub struct InstalledApp {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub port: Option<String>,
    pub scheme: Option<String>,
    pub index_path: Option<String>,
    pub source: Option<String>,
    pub installed_at: i64,
    pub status: String,
    /// users = tous les comptes connectés · admin = administrateurs seulement
    pub access: String,
}

pub fn app_dir(st: &AppState, id: &str) -> String {
    format!("{}/{}", st.cfg.apps_dir, id)
}

pub fn app_compose(st: &AppState, id: &str) -> String {
    format!("{}/docker-compose.yml", app_dir(st, id))
}

async fn app_status(st: &AppState, id: &str) -> String {
    let f = app_compose(st, id);
    match compose(&["-p", id, "-f", &f, "ps", "-a", "--format", "json"]).await {
        Ok(out) => {
            // selon la version : un tableau JSON ou une ligne par conteneur
            let items: Vec<Value> = serde_json::from_str::<Vec<Value>>(&out).unwrap_or_else(|_| json_lines(&out));
            if items.is_empty() {
                return "stopped".into();
            }
            let running = items.iter().filter(|c| c["State"].as_str() == Some("running")).count();
            if running == items.len() { "running".into() } else if running == 0 { "stopped".into() } else { "partial".into() }
        }
        Err(_) => "unknown".into(),
    }
}

async fn list_apps(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<InstalledApp>>> {
    let rows: Vec<InstalledApp> = {
        let db = st.db();
        let mut s = db.prepare("SELECT id,title,icon,port,scheme,index_path,source,installed_at,access FROM apps ORDER BY title")?;
        let it = s.query_map([], |r| {
            Ok(InstalledApp {
                id: r.get(0)?, title: r.get(1)?, icon: r.get(2)?, port: r.get(3)?, scheme: r.get(4)?,
                index_path: r.get(5)?, source: r.get(6)?, installed_at: r.get(7)?, status: String::new(),
                access: r.get(8)?,
            })
        })?;
        it.filter_map(|x| x.ok()).filter(|a: &InstalledApp| u.is_admin() || a.access != "admin").collect()
    };
    let mut out = vec![];
    for mut a in rows {
        a.status = app_status(&st, &a.id).await;
        out.push(a);
    }
    Ok(Json(out))
}

pub struct AppMeta {
    pub title: String,
    pub icon: Option<String>,
    pub port: Option<String>,
    pub scheme: Option<String>,
    pub index_path: Option<String>,
    pub source: String,
}

/// Installe (ou réinstalle) une application à partir d'un fichier compose.
pub async fn install_compose(st: &AppState, id: &str, compose_yaml: &str, meta: AppMeta) -> anyhow::Result<()> {
    let dir = app_dir(st, id);
    std::fs::create_dir_all(&dir)?;
    std::fs::create_dir_all(format!("{}/{}", st.cfg.appdata_dir, id))?;
    // variables utilisées par les catalogues CasaOS/ZimaOS
    let tz = cmd::run("timedatectl", &["show", "-p", "Timezone", "--value"]).await.unwrap_or_else(|_| "Europe/Paris".into());
    let env = format!(
        "AppID={id}\nPUID=1000\nPGID=1000\nTZ={}\nDATA_ROOT={}\n",
        tz.trim(), st.cfg.data_root
    );
    std::fs::write(format!("{dir}/.env"), env)?;
    std::fs::write(app_compose(st, id), compose_yaml)?;
    let f = app_compose(st, id);
    compose(&["-p", id, "-f", &f, "--env-file", &format!("{dir}/.env"), "pull"]).await.ok();
    compose(&["-p", id, "-f", &f, "--env-file", &format!("{dir}/.env"), "up", "-d", "--remove-orphans"]).await?;
    st.db().execute(
        "INSERT INTO apps(id,title,icon,port,scheme,index_path,source,installed_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(id) DO UPDATE SET title=excluded.title, icon=excluded.icon, port=excluded.port,
         scheme=excluded.scheme, index_path=excluded.index_path, source=excluded.source",
        params![id, meta.title, meta.icon, meta.port, meta.scheme, meta.index_path, meta.source, now()],
    )?;
    Ok(())
}

async fn app_action(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(a): Json<Action>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let f = app_compose(&st, &id);
    let envf = format!("{}/.env", app_dir(&st, &id));
    let base = ["-p", id.as_str(), "-f", f.as_str(), "--env-file", envf.as_str()];
    match a.action.as_str() {
        "start" => { compose(&[&base[..], &["up", "-d"]].concat()).await?; }
        "stop" => { compose(&[&base[..], &["stop"]].concat()).await?; }
        "restart" => { compose(&[&base[..], &["restart"]].concat()).await?; }
        "update" => {
            let st2 = st.clone();
            let id2 = id.clone();
            let job = st.jobs.spawn("app", &format!("Mise à jour de {id}"), move |_j, _jid| async move {
                let f = app_compose(&st2, &id2);
                let envf = format!("{}/.env", app_dir(&st2, &id2));
                compose(&["-p", &id2, "-f", &f, "--env-file", &envf, "pull"]).await?;
                compose(&["-p", &id2, "-f", &f, "--env-file", &envf, "up", "-d", "--remove-orphans"]).await?;
                Ok(format!("{id2} est à jour"))
            });
            return Ok(Json(json!({ "job": job })));
        }
        "uninstall" | "uninstall_purge" => {
            compose(&[&base[..], &["down", "--remove-orphans"]].concat()).await.ok();
            let _ = std::fs::remove_dir_all(app_dir(&st, &id));
            if a.action == "uninstall_purge" {
                let _ = std::fs::remove_dir_all(format!("{}/{}", st.cfg.appdata_dir, id));
            }
            st.db().execute("DELETE FROM apps WHERE id=?1", [&id])?;
            crate::firewall::remove_app_rules(&st, &id).await;
        }
        _ => return Err(ApiError::bad("action inconnue")),
    }
    Ok(Json(json!({ "ok": true })))
}

async fn get_app_compose(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    let y = std::fs::read_to_string(app_compose(&st, &id)).map_err(|_| ApiError::not_found("application introuvable"))?;
    Ok(Json(json!({ "compose": y })))
}

#[derive(Deserialize)]
struct ComposeBody {
    compose: String,
}

async fn put_app_compose(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<ComposeBody>) -> ApiResult<Json<Value>> {
    let id = safe_name(&id)?;
    serde_yaml::from_str::<serde_yaml::Value>(&b.compose).map_err(|e| ApiError::bad(format!("YAML invalide : {e}")))?;
    let (title, icon, port, scheme, index_path, source): (String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>) =
        st.db().query_row("SELECT title,icon,port,scheme,index_path,source FROM apps WHERE id=?1", [&id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?;
    install_compose(&st, &id, &b.compose, AppMeta { title, icon, port, scheme, index_path, source: source.unwrap_or_default() }).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Installation personnalisée : soit un compose collé, soit un formulaire simple.
#[derive(Deserialize)]
struct CustomInstall {
    id: String,
    title: Option<String>,
    icon: Option<String>,
    compose: Option<String>,
    image: Option<String>,
    #[serde(default)]
    ports: Vec<PortMap>,
    #[serde(default)]
    volumes: Vec<VolMap>,
    #[serde(default)]
    env: Vec<EnvVar>,
    network: Option<String>,
    restart: Option<String>,
    privileged: Option<bool>,
    webui_port: Option<String>,
}

#[derive(Deserialize)]
struct PortMap { host: String, container: String, #[serde(default)] protocol: String }
#[derive(Deserialize)]
struct VolMap { host: String, container: String }
#[derive(Deserialize)]
struct EnvVar { key: String, value: String }

async fn custom_install(_a: AdminUser, State(st): State<AppState>, Json(c): Json<CustomInstall>) -> ApiResult<Json<Value>> {
    let id = safe_name(&c.id.to_lowercase())?;
    let yaml = if let Some(y) = c.compose.clone().filter(|y| !y.trim().is_empty()) {
        serde_yaml::from_str::<serde_yaml::Value>(&y).map_err(|e| ApiError::bad(format!("YAML invalide : {e}")))?;
        y
    } else {
        let image = c.image.clone().ok_or_else(|| ApiError::bad("image Docker manquante"))?;
        safe_id(&image)?;
        let mut svc = serde_json::Map::new();
        svc.insert("image".into(), json!(image));
        svc.insert("container_name".into(), json!(id));
        svc.insert("restart".into(), json!(c.restart.clone().unwrap_or_else(|| "unless-stopped".into())));
        if !c.ports.is_empty() {
            svc.insert("ports".into(), json!(c.ports.iter().map(|p| {
                let proto = if p.protocol == "udp" { "/udp" } else { "" };
                format!("{}:{}{}", p.host, p.container, proto)
            }).collect::<Vec<_>>()));
        }
        if !c.volumes.is_empty() {
            svc.insert("volumes".into(), json!(c.volumes.iter().map(|v| format!("{}:{}", v.host, v.container)).collect::<Vec<_>>()));
        }
        if !c.env.is_empty() {
            let m: serde_json::Map<String, Value> = c.env.iter().map(|e| (e.key.clone(), json!(e.value))).collect();
            svc.insert("environment".into(), Value::Object(m));
        }
        if let Some(n) = c.network.clone().filter(|n| !n.is_empty()) {
            svc.insert("network_mode".into(), json!(n));
        }
        if c.privileged == Some(true) {
            svc.insert("privileged".into(), json!(true));
        }
        let doc = json!({ "name": id, "services": { id.clone(): Value::Object(svc) } });
        serde_yaml::to_string(&doc).map_err(|e| ApiError::bad(e.to_string()))?
    };
    let st2 = st.clone();
    let meta = AppMeta {
        title: c.title.clone().unwrap_or_else(|| id.clone()),
        icon: c.icon.clone(),
        port: c.webui_port.clone().or_else(|| c.ports.first().map(|p| p.host.clone())),
        scheme: Some("http".into()),
        index_path: Some("/".into()),
        source: "custom".into(),
    };
    let id2 = id.clone();
    let job = st.jobs.spawn("app", &format!("Installation de {id}"), move |_j, _jid| async move {
        install_compose(&st2, &id2, &yaml, meta).await?;
        Ok(format!("{id2} installée"))
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct Access {
    access: String,
}

async fn set_access(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(a): Json<Access>) -> ApiResult<Json<Value>> {
    if a.access != "users" && a.access != "admin" {
        return Err(ApiError::bad("accès inconnu (users ou admin)"));
    }
    let n = st.db().execute("UPDATE apps SET access=?1 WHERE id=?2", rusqlite::params![a.access, safe_name(&id)?])?;
    if n == 0 {
        return Err(ApiError::not_found("application introuvable"));
    }
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/docker/containers", get(containers))
        .route("/docker/stats", get(stats))
        .route("/docker/containers/:id/action", post(container_action))
        .route("/docker/containers/:id/logs", get(logs))
        .route("/docker/containers/:id", get(inspect))
        .route("/docker/images", get(images).post(pull))
        .route("/docker/images/:id", axum::routing::delete(remove_image))
        .route("/docker/prune", post(prune))
        .route("/docker/volumes", get(volumes))
        .route("/docker/volumes/:id", axum::routing::delete(remove_volume))
        .route("/docker/networks", get(networks).post(create_network))
        .route("/docker/networks/:id", axum::routing::delete(remove_network))
        .route("/apps", get(list_apps))
        .route("/apps/custom", post(custom_install))
        .route("/apps/:id/action", post(app_action))
        .route("/apps/:id/compose", get(get_app_compose).put(put_app_compose))
        .route("/apps/:id/access", axum::routing::put(set_access))
}
