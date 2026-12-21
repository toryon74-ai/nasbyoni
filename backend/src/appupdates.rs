//! « Mise à jour disponible » sur les applis, comme ZimaOS : on compare l'empreinte de l'image
//! installée avec celle publiée sur le registre (Docker Hub, ghcr.io, lscr.io…), sans rien télécharger.

use crate::{auth::AdminUser, cmd, db, docker::{app_compose, compose, json_lines}, state::AppState};
use axum::{extract::State, routing::{get, post}, Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// « nginx » → (registry-1.docker.io, library/nginx, latest)
fn parse_ref(r: &str) -> Option<(String, String, String)> {
    let r = r.split('@').next()?;
    let (name, tag) = match r.rsplit_once(':') {
        Some((n, t)) if !t.contains('/') => (n.to_string(), t.to_string()),
        _ => (r.to_string(), "latest".to_string()),
    };
    let mut parts: Vec<&str> = name.split('/').collect();
    let host = if parts.len() > 1 && (parts[0].contains('.') || parts[0].contains(':') || parts[0] == "localhost") {
        parts.remove(0).to_string()
    } else {
        "registry-1.docker.io".to_string()
    };
    let host = if host == "docker.io" { "registry-1.docker.io".to_string() } else { host };
    let mut repo = parts.join("/");
    if host == "registry-1.docker.io" && !repo.contains('/') {
        repo = format!("library/{repo}");
    }
    Some((host, repo, tag))
}

const ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json, application/vnd.oci.image.manifest.v1+json";

/// Empreinte publiée sur le registre pour cette image.
async fn remote_digest(c: &reqwest::Client, image: &str) -> anyhow::Result<String> {
    let (host, repo, tag) = parse_ref(image).ok_or_else(|| anyhow::anyhow!("image invalide"))?;
    let url = format!("https://{host}/v2/{repo}/manifests/{tag}");
    let mut r = c.head(&url).header("accept", ACCEPT).send().await?;
    if r.status() == 401 {
        // jeton anonyme (en-tête WWW-Authenticate : Bearer realm=…,service=…,scope=…)
        let h = r.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let get = |k: &str| h.split(&format!("{k}=\"")).nth(1).and_then(|x| x.split('"').next()).map(String::from);
        let realm = get("realm").ok_or_else(|| anyhow::anyhow!("registre sans jeton"))?;
        let mut q = vec![];
        if let Some(s) = get("service") { q.push(("service", s)); }
        q.push(("scope", get("scope").unwrap_or_else(|| format!("repository:{repo}:pull"))));
        let tok: Value = c.get(&realm).query(&q).send().await?.json().await?;
        let t = tok["token"].as_str().or(tok["access_token"].as_str()).unwrap_or("").to_string();
        r = c.head(&url).header("accept", ACCEPT).bearer_auth(t).send().await?;
    }
    if !r.status().is_success() {
        anyhow::bail!("registre : {}", r.status());
    }
    r.headers().get("docker-content-digest").and_then(|v| v.to_str().ok()).map(String::from)
        .ok_or_else(|| anyhow::anyhow!("pas d'empreinte"))
}

/// Empreintes locales connues pour une image (RepoDigests).
async fn local_digests(image: &str) -> Vec<String> {
    let out = cmd::run("docker", &["image", "inspect", "--format", "{{json .RepoDigests}}", image]).await.unwrap_or_default();
    serde_json::from_str::<Vec<String>>(out.trim()).unwrap_or_default()
        .into_iter().filter_map(|d| d.split('@').nth(1).map(String::from)).collect()
}

async fn app_images(st: &AppState, app: &str) -> Vec<String> {
    let f = app_compose(st, app);
    let out = compose(&["-p", app, "-f", &f, "ps", "-a", "--format", "json"]).await.unwrap_or_default();
    let cs = serde_json::from_str::<Vec<Value>>(&out).unwrap_or_else(|_| json_lines(&out));
    let mut v: Vec<String> = cs.iter().filter_map(|c| c["Image"].as_str().map(String::from)).collect();
    v.sort();
    v.dedup();
    v
}

pub fn cached(st: &AppState) -> BTreeMap<String, Value> {
    db::get_setting(&st.db(), "app_updates").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Après une mise à jour réussie, le badge disparaît tout de suite.
pub fn clear(st: &AppState, id: &str) {
    let mut c = cached(st);
    if let Some(v) = c.get_mut(id) {
        v["available"] = json!(false);
        let _ = db::set_setting(&st.db(), "app_updates", &serde_json::to_string(&c).unwrap_or_default());
    }
}

/// Vérifie toutes les applis installées.
pub async fn check_all(st: &AppState) -> BTreeMap<String, Value> {
    let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().unwrap();
    let ids: Vec<String> = {
        let db = st.db();
        let mut s = match db.prepare("SELECT id FROM apps") { Ok(s) => s, Err(_) => return BTreeMap::new() };
        let v = s.query_map([], |r| r.get(0)).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default();
        v
    };
    let mut res = BTreeMap::new();
    for id in ids {
        let mut avail = false;
        let mut err = None;
        let mut images = vec![];
        for img in app_images(st, &id).await {
            let local = local_digests(&img).await;
            if local.is_empty() {
                continue; // image construite sur place : rien à comparer
            }
            match remote_digest(&c, &img).await {
                Ok(d) => {
                    let up = !local.contains(&d);
                    if up { avail = true; }
                    images.push(json!({ "image": img, "update": up }));
                }
                Err(e) => err = Some(e.to_string()),
            }
        }
        res.insert(id, json!({ "available": avail, "images": images, "error": err, "checked": db::now() }));
    }
    let _ = db::set_setting(&st.db(), "app_updates", &serde_json::to_string(&res).unwrap_or_default());
    res
}

pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        loop {
            if !st.cfg.dev_mode {
                let before = cached(&st);
                let now = check_all(&st).await;
                for (id, v) in &now {
                    let was = before.get(id).map(|b| b["available"] == true).unwrap_or(false);
                    if v["available"] == true && !was {
                        crate::notify::send(&st, crate::notify::Level::Info, "update", &format!("Mise à jour disponible : {id}"),
                            "Une nouvelle version de cette application est disponible (menu ⋯ › Mettre à jour).", Some(&format!("appupd:{id}")), 86400 * 7);
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(12 * 3600)).await;
        }
    });
}

async fn get_updates(_u: crate::auth::AuthUser, State(st): State<AppState>) -> Json<BTreeMap<String, Value>> {
    Json(cached(&st))
}
async fn post_check(_a: AdminUser, State(st): State<AppState>) -> Json<BTreeMap<String, Value>> {
    Json(check_all(&st).await)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/apps/updates", get(get_updates)).route("/apps/updates/check", post(post_check))
}

#[cfg(test)]
mod tests {
    use super::parse_ref;
    #[test]
    fn refs() {
        assert_eq!(parse_ref("nginx").unwrap(), ("registry-1.docker.io".into(), "library/nginx".into(), "latest".into()));
        assert_eq!(parse_ref("jellyfin/jellyfin:10.9").unwrap(), ("registry-1.docker.io".into(), "jellyfin/jellyfin".into(), "10.9".into()));
        assert_eq!(parse_ref("lscr.io/linuxserver/plex:latest").unwrap(), ("lscr.io".into(), "linuxserver/plex".into(), "latest".into()));
        assert_eq!(parse_ref("ghcr.io/home-assistant/home-assistant:stable").unwrap().1, "home-assistant/home-assistant");
        assert_eq!(parse_ref("localhost:5000/x").unwrap(), ("localhost:5000".into(), "x".into(), "latest".into()));
    }
}
