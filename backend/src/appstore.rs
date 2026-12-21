//! Boutique d'applications. Compatible avec les catalogues CasaOS / ZimaOS
//! (dossiers Apps/<nom>/docker-compose.yml avec un bloc `x-casaos`)
//! et avec le catalogue propre à nasbyoni (même format). Plusieurs sources possibles.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd::{self, safe_name},
    docker::{install_compose, AppMeta},
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{delete, get, post},
    Json, Router,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};

#[derive(Serialize, Deserialize, Clone)]
pub struct StoreApp {
    pub id: String,
    pub source_id: i64,
    pub source: String,
    pub title: String,
    pub tagline: String,
    pub description: String,
    pub icon: String,
    pub category: String,
    pub developer: String,
    pub port: String,
    pub scheme: String,
    pub index: String,
    pub screenshots: Vec<String>,
    pub architectures: Vec<String>,
    #[serde(skip_serializing)]
    pub compose_path: String,
}

#[derive(Serialize)]
struct Source {
    id: i64,
    name: String,
    url: String,
    kind: String,
    apps: usize,
}

fn store_dir(st: &AppState, id: i64) -> PathBuf {
    PathBuf::from(format!("{}/store/{}", st.cfg.state_dir, id))
}

fn sources(st: &AppState) -> Vec<(i64, String, String, String)> {
    let db = st.db();
    let mut s = match db.prepare("SELECT id,name,url,kind FROM appsources ORDER BY id") { Ok(s) => s, Err(_) => return vec![] };
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map(|it| it.filter_map(|x| x.ok()).collect())
        .unwrap_or_default()
}

fn localized(v: &serde_yaml::Value, lang: &str) -> String {
    match v {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Mapping(m) => {
            for k in [lang, "fr_fr", "en_us", "en_US", "en"] {
                if let Some(serde_yaml::Value::String(s)) = m.get(serde_yaml::Value::String(k.into())) {
                    if !s.is_empty() {
                        return s.clone();
                    }
                }
            }
            m.values().find_map(|x| x.as_str().map(String::from)).unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn ystr(v: &serde_yaml::Value) -> String {
    match v {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Catégories des catalogues CasaOS (en anglais) ramenées aux catégories de nasbyoni.
fn french_category(c: &str) -> String {
    let l = c.trim().to_lowercase();
    let fr = match l.as_str() {
        "" => "Autre",
        "media" | "multimedia" | "video" | "music" | "gallery" | "photos" => "Médias",
        "productivity" | "office" | "documents" => "Productivité",
        "ai" | "artificial intelligence" | "llm" => "IA",
        "networking" | "network" | "vpn" | "proxy" => "Réseau",
        "developer" | "development" | "dev" | "devops" => "Développement",
        "home" | "home automation" | "smart home" | "iot" => "Maison connectée",
        "finance" | "money" => "Finances",
        "social" | "chat" | "communication" => "Communication",
        "utilities" | "utility" | "tools" | "management" | "monitoring" => "Outils",
        "downloader" | "download" | "downloads" => "Téléchargement",
        "backup" | "storage" | "file" | "files" | "sync" => "Fichiers",
        "security" | "password" => "Sécurité",
        "games" | "gaming" => "Jeux",
        "cloud" => "Cloud",
        _ => return c.trim().to_string(),
    };
    fr.to_string()
}

fn parse_app(path: &FsPath, dir_name: &str, source_id: i64, source: &str) -> Option<StoreApp> {
    let text = std::fs::read_to_string(path).ok()?;
    let doc: serde_yaml::Value = serde_yaml::from_str(&text).ok()?;
    let x = doc.get("x-casaos").or_else(|| doc.get("x-nasbyoni"))?;
    let id = doc.get("name").map(ystr).filter(|s| !s.is_empty()).unwrap_or_else(|| dir_name.to_lowercase());
    let id: String = id.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let list = |k: &str| -> Vec<String> {
        x.get(k).and_then(|v| v.as_sequence()).map(|s| s.iter().map(ystr).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
    };
    Some(StoreApp {
        id,
        source_id,
        source: source.into(),
        title: x.get("title").map(|v| localized(v, "fr_fr")).filter(|s| !s.is_empty()).unwrap_or_else(|| dir_name.into()),
        tagline: x.get("tagline").map(|v| localized(v, "fr_fr")).unwrap_or_default(),
        description: x.get("description").map(|v| localized(v, "fr_fr")).unwrap_or_default(),
        icon: x.get("icon").map(ystr).unwrap_or_default(),
        category: french_category(&x.get("category").map(ystr).unwrap_or_default()),
        developer: x.get("developer").map(ystr).or_else(|| x.get("author").map(ystr)).unwrap_or_default(),
        port: x.get("port_map").map(ystr).unwrap_or_default(),
        scheme: x.get("scheme").map(ystr).filter(|s| !s.is_empty()).unwrap_or_else(|| "http".into()),
        index: x.get("index").map(ystr).filter(|s| !s.is_empty()).unwrap_or_else(|| "/".into()),
        screenshots: list("screenshot_link"),
        architectures: list("architectures"),
        compose_path: path.to_string_lossy().to_string(),
    })
}

/// Trouve le dossier « Apps » d'un catalogue (à la racine ou un niveau plus bas)
fn find_apps_dir(root: &FsPath) -> Option<PathBuf> {
    let direct = root.join("Apps");
    if direct.is_dir() {
        return Some(direct);
    }
    for e in std::fs::read_dir(root).ok()?.flatten() {
        let p = e.path().join("Apps");
        if p.is_dir() {
            return Some(p);
        }
    }
    if root.is_dir() { Some(root.to_path_buf()) } else { None }
}

fn scan(root: &FsPath, source_id: i64, source: &str) -> Vec<StoreApp> {
    let Some(apps) = find_apps_dir(root) else { return vec![] };
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(&apps) {
        for e in rd.flatten() {
            let dir_name = e.file_name().to_string_lossy().to_string();
            for f in ["docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml"] {
                let p = e.path().join(f);
                if p.is_file() {
                    if let Some(a) = parse_app(&p, &dir_name, source_id, source) {
                        out.push(a);
                    }
                    break;
                }
            }
        }
    }
    out
}

pub fn catalog(st: &AppState) -> Vec<StoreApp> {
    let mut all = vec![];
    for (id, name, url, kind) in sources(st) {
        let root = if kind == "dir" {
            if url == "builtin" { PathBuf::from(&st.cfg.builtin_store) } else { PathBuf::from(&url) }
        } else {
            store_dir(st, id)
        };
        all.extend(scan(&root, id, &name));
    }
    // dédoublonnage : la première source (nasbyoni) est prioritaire
    let mut seen = std::collections::HashSet::new();
    all.retain(|a| seen.insert(a.id.clone()));
    all.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    all
}

async fn list_apps(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let installed: Vec<String> = {
        let db = st.db();
        let mut s = db.prepare("SELECT id FROM apps")?;
        let it = s.query_map([], |r| r.get::<_, String>(0))?;
        it.filter_map(|x| x.ok()).collect()
    };
    let cat = catalog(&st);
    let mut cats: Vec<String> = cat.iter().map(|a| a.category.clone()).collect();
    cats.sort();
    cats.dedup();
    let apps: Vec<Value> = cat
        .into_iter()
        .map(|a| {
            let mut v = serde_json::to_value(&a).unwrap_or(Value::Null);
            v["installed"] = json!(installed.contains(&a.id));
            v
        })
        .collect();
    Ok(Json(json!({ "apps": apps, "categories": cats })))
}

async fn app_compose(_u: AuthUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let app = catalog(&st).into_iter().find(|a| a.id == id).ok_or_else(|| ApiError::not_found("application introuvable"))?;
    let y = std::fs::read_to_string(&app.compose_path)?;
    Ok(Json(json!({ "app": app, "compose": y })))
}

#[derive(Deserialize)]
struct InstallReq {
    id: String,
    /// compose modifié par l'utilisateur avant installation (optionnel)
    compose: Option<String>,
}

async fn install(_a: AdminUser, State(st): State<AppState>, Json(r): Json<InstallReq>) -> ApiResult<Json<Value>> {
    let app = catalog(&st).into_iter().find(|a| a.id == r.id).ok_or_else(|| ApiError::not_found("application introuvable"))?;
    let id = safe_name(&app.id)?;
    let yaml = match r.compose.filter(|c| !c.trim().is_empty()) {
        Some(c) => {
            serde_yaml::from_str::<serde_yaml::Value>(&c).map_err(|e| ApiError::bad(format!("YAML invalide : {e}")))?;
            c
        }
        None => std::fs::read_to_string(&app.compose_path)?,
    };
    let st2 = st.clone();
    let title = app.title.clone();
    let job = st.jobs.spawn("app", &format!("Installation de {title}"), move |jobs, jid| async move {
        jobs.progress(&jid, -1.0, "téléchargement des images Docker…");
        install_compose(&st2, &id, &yaml, AppMeta {
            title: app.title.clone(),
            icon: Some(app.icon.clone()),
            port: Some(app.port.clone()),
            scheme: Some(app.scheme.clone()),
            index_path: Some(app.index.clone()),
            source: app.source.clone(),
        })
        .await?;
        // ports « accès direct » demandés par l'app (DNS, VPN…) et niveau d'accès
        crate::firewall::add_app_rules(&st2, &id, &app.title, crate::firewall::app_direct_ports(&yaml)).await;
        let doc: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap_or(serde_yaml::Value::Null);
        if doc.get("x-nasbyoni").and_then(|x| x.get("access")).and_then(|v| v.as_str()) == Some("admin") {
            let _ = st2.db().execute("UPDATE apps SET access='admin' WHERE id=?1", [&id]);
        }
        Ok(format!("{} est installée", app.title))
    });
    Ok(Json(json!({ "job": job })))
}

async fn get_sources(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Source>>> {
    let mut v = vec![];
    for (id, name, url, kind) in sources(&st) {
        let root = if kind == "dir" {
            if url == "builtin" { PathBuf::from(&st.cfg.builtin_store) } else { PathBuf::from(&url) }
        } else {
            store_dir(&st, id)
        };
        v.push(Source { apps: scan(&root, id, &name).len(), id, name, url, kind });
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct NewSource {
    name: String,
    url: String,
}

async fn add_source(_a: AdminUser, State(st): State<AppState>, Json(s): Json<NewSource>) -> ApiResult<Json<Value>> {
    let kind = if s.url.starts_with("https://") || s.url.starts_with("http://") { "zip" } else { "dir" };
    if kind == "dir" && !FsPath::new(&s.url).is_dir() {
        return Err(ApiError::bad("URL https://…zip ou dossier local attendu"));
    }
    st.db().execute("INSERT INTO appsources(name,url,kind) VALUES(?1,?2,?3)", params![s.name, s.url, kind])?;
    let id = st.db().last_insert_rowid();
    let job = refresh_one(&st, id, s.url, kind.into());
    Ok(Json(json!({ "ok": true, "job": job })))
}

async fn del_source(_a: AdminUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    st.db().execute("DELETE FROM appsources WHERE id=?1", [id])?;
    let _ = std::fs::remove_dir_all(store_dir(&st, id));
    Ok(Json(json!({ "ok": true })))
}

/// Télécharge et décompresse un catalogue en ligne (zip). Un seul téléchargement à la fois par source.
async fn download_catalog(dir: std::path::PathBuf, url: String) -> anyhow::Result<String> {
    static BUSY: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    let key = dir.display().to_string();
    if !BUSY.get_or_init(Default::default).lock().unwrap().insert(key.clone()) {
        return Ok("Catalogue déjà en cours de mise à jour".into());
    }
    let r = async {
        let tmp = format!("{}.zip", dir.display());
        cmd::run("curl", &["-fsSL", "--retry", "2", "--max-time", "300", "-o", &tmp, &url]).await?;
        let new_dir = format!("{}.new", dir.display());
        let _ = std::fs::remove_dir_all(&new_dir);
        std::fs::create_dir_all(&new_dir)?;
        cmd::run("unzip", &["-q", "-o", &tmp, "-d", &new_dir]).await?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(&new_dir, &dir)?;
        let _ = std::fs::remove_file(&tmp);
        anyhow::Ok("Catalogue à jour".to_string())
    }
    .await;
    BUSY.get().unwrap().lock().unwrap().remove(&key);
    r
}

fn refresh_one(st: &AppState, id: i64, url: String, kind: String) -> Option<String> {
    if kind != "zip" {
        return None;
    }
    let dir = store_dir(st, id);
    Some(st.jobs.spawn("store", "Mise à jour du catalogue d'applications", move |_j, _jid| download_catalog(dir, url)))
}

/// Au démarrage puis chaque jour : télécharge les catalogues en ligne jamais reçus ou vieux d'un jour.
pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        loop {
            for (id, _, url, kind) in sources(&st) {
                let dir = store_dir(&st, id);
                let old = std::fs::metadata(&dir).and_then(|m| m.modified()).ok()
                    .and_then(|t| t.elapsed().ok()).map(|e| e.as_secs() > 86400).unwrap_or(true);
                // en arrière-plan et sans tâche visible : pas d'alerte rouge si Internet n'est pas encore là
                if old && kind == "zip" {
                    if let Err(e) = download_catalog(store_dir(&st, id), url).await {
                        tracing::info!("catalogue {id} : pas encore téléchargé ({e})");
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600 * 6)).await;
        }
    });
}

async fn refresh(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let jobs: Vec<String> = sources(&st).into_iter().filter_map(|(id, _, url, kind)| refresh_one(&st, id, url, kind)).collect();
    Ok(Json(json!({ "jobs": jobs })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/store/apps", get(list_apps))
        .route("/store/apps/:id", get(app_compose))
        .route("/store/install", post(install))
        .route("/store/refresh", post(refresh))
        .route("/store/sources", get(get_sources).post(add_source))
        .route("/store/sources/:id", delete(del_source))
}
