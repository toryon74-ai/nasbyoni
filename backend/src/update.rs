//! Mises à jour depuis GitHub (ou un serveur personnel), sans jamais réinstaller l'OS.
//!
//! Une « release » GitHub contient :
//!   nasbyoni-<v>-app.tar.gz        mise à jour rapide : API + interface + scripts (sans redémarrage)
//!   nasbyoni-<v>-rootfs.squashfs   mise à jour complète du système (A/B, un redémarrage)
//!   SHA256SUMS                     sommes de contrôle
//! Le workflow .github/workflows/release.yml construit et publie tout ça à chaque tag « vX.Y.Z ».

use crate::{
    auth::{AdminUser, AuthUser},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use tokio::io::{AsyncBufReadExt, BufReader};

const UA: &str = "nasbyoni-updater";

pub fn last() -> &'static Mutex<Option<Value>> {
    static L: OnceLock<Mutex<Option<Value>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(None))
}

fn release_file_value(key: &str) -> Option<String> {
    std::fs::read_to_string("/etc/nasbyoni-release").ok()?.lines().find_map(|l| {
        l.strip_prefix(&format!("{key}=")).map(|v| v.trim_matches('"').to_string()).filter(|v| !v.is_empty())
    })
}

#[derive(Clone)]
struct Conf {
    source: String, // github | url
    repo: String,
    token: String,
    prerelease: bool,
    url: String,
    auto_check: bool,
}

fn conf(st: &AppState) -> Conf {
    let db = st.db();
    let g = |k: &str| db::get_setting(&db, k);
    let repo = g("update_repo").or_else(|| release_file_value("GITHUB_REPO")).unwrap_or_default();
    Conf {
        source: g("update_source").unwrap_or_else(|| if repo.is_empty() { "url".into() } else { "github".into() }),
        repo,
        token: g("update_token").unwrap_or_default(),
        prerelease: g("update_prerelease").as_deref() == Some("1"),
        url: g("update_url").unwrap_or_else(|| st.cfg.update_url.clone()),
        auto_check: g("update_auto").as_deref() != Some("0"),
    }
}

/// Compare deux versions « 1.2.10 » / « v1.3.0-rc1 ». >0 si a > b.
pub fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> (Vec<u64>, String) {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let (main, pre) = s.split_once('-').unwrap_or((s, ""));
        (main.split('.').map(|x| x.parse().unwrap_or(0)).collect(), pre.to_string())
    };
    let (ma, pa) = parse(a);
    let (mb, pb) = parse(b);
    for i in 0..ma.len().max(mb.len()) {
        let x = ma.get(i).copied().unwrap_or(0);
        let y = mb.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    // une version finale est plus récente que ses pré-versions
    match (pa.is_empty(), pb.is_empty()) {
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        _ => pa.cmp(&pb),
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().user_agent(UA).timeout(std::time::Duration::from_secs(30)).build().unwrap()
}

async fn gh_get(c: &Conf, url: &str, accept: &str) -> anyhow::Result<reqwest::Response> {
    let mut r = http().get(url).header("accept", accept).header("x-github-api-version", "2022-11-28");
    if !c.token.is_empty() {
        r = r.bearer_auth(&c.token);
    }
    let resp = r.send().await?;
    if resp.status() == 404 {
        anyhow::bail!("dépôt ou release introuvable (dépôt privé ? ajoutez un jeton d'accès)");
    }
    if resp.status() == 403 || resp.status() == 429 {
        anyhow::bail!("GitHub a refusé l'accès ({}) : limite de l'API atteinte ou jeton invalide", resp.status());
    }
    if !resp.status().is_success() {
        anyhow::bail!("GitHub a répondu {}", resp.status());
    }
    Ok(resp)
}

/// Asset d'une release : URL de téléchargement + somme SHA-256
fn asset(rel: &Value, suffix: &str) -> Option<Value> {
    rel["assets"].as_array()?.iter().find(|a| a["name"].as_str().map(|n| n.ends_with(suffix)).unwrap_or(false)).cloned()
}

async fn check_github(c: &Conf) -> anyhow::Result<Value> {
    if !c.repo.contains('/') || c.repo.contains("..") || c.repo.chars().any(|ch| !(ch.is_ascii_alphanumeric() || "-_./".contains(ch))) {
        anyhow::bail!("dépôt GitHub invalide (format attendu : utilisateur/depot)");
    }
    let rel: Value = if c.prerelease {
        let list: Vec<Value> = gh_get(c, &format!("https://api.github.com/repos/{}/releases?per_page=15", c.repo), "application/vnd.github+json").await?.json().await?;
        list.into_iter().find(|r| r["draft"] != true).ok_or_else(|| anyhow::anyhow!("aucune release publiée"))?
    } else {
        gh_get(c, &format!("https://api.github.com/repos/{}/releases/latest", c.repo), "application/vnd.github+json").await?.json().await?
    };
    // sommes de contrôle : champ « digest » de GitHub, sinon fichier SHA256SUMS
    let mut sums: std::collections::HashMap<String, String> = Default::default();
    if let Some(s) = asset(&rel, "SHA256SUMS") {
        let url = if c.token.is_empty() { s["browser_download_url"].as_str().unwrap_or("").to_string() } else { s["url"].as_str().unwrap_or("").to_string() };
        if let Ok(r) = gh_get(c, &url, "application/octet-stream").await {
            for l in r.text().await.unwrap_or_default().lines() {
                if let Some((h, f)) = l.split_once(char::is_whitespace) {
                    sums.insert(f.trim().trim_start_matches('*').to_string(), h.trim().to_string());
                }
            }
        }
    }
    let pack = |a: Option<Value>| -> Value {
        let Some(a) = a else { return Value::Null };
        let name = a["name"].as_str().unwrap_or("").to_string();
        let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(String::from).or_else(|| sums.get(&name).cloned());
        json!({
            "name": name, "size": a["size"],
            "url": if c.token.is_empty() { a["browser_download_url"].clone() } else { a["url"].clone() },
            "sha256": sha,
        })
    };
    let tag = rel["tag_name"].as_str().unwrap_or("").to_string();
    Ok(json!({
        "latest": tag.trim_start_matches(['v', 'V']),
        "tag": tag,
        "name": rel["name"],
        "notes": rel["body"],
        "published_at": rel["published_at"],
        "html_url": rel["html_url"],
        "prerelease": rel["prerelease"],
        "app": pack(asset(&rel, "-app.tar.gz")),
        "system": pack(asset(&rel, "-rootfs.squashfs")),
    }))
}

async fn check_url(c: &Conf) -> anyhow::Result<Value> {
    let m: Value = http().get(&c.url).send().await?.error_for_status()?.json().await?;
    let mk = |k: &str| if m[k].is_object() { m[k].clone() } else { Value::Null };
    let system = if m["url"].is_string() { json!({ "url": m["url"], "sha256": m["sha256"], "name": "rootfs.squashfs" }) } else { mk("system") };
    Ok(json!({ "latest": m["version"], "notes": m["notes"], "app": mk("app"), "system": system }))
}

pub async fn check(st: &AppState) -> Value {
    let c = conf(st);
    let current = crate::system::os_version();
    let r = if c.source == "github" { check_github(&c).await } else { check_url(&c).await };
    let v = match r {
        Ok(mut v) => {
            let latest = v["latest"].as_str().unwrap_or("").to_string();
            v["available"] = json!(!latest.is_empty() && cmp_versions(&latest, &current) == std::cmp::Ordering::Greater);
            v
        }
        Err(e) => json!({ "available": false, "error": format!("{e:#}") }),
    };
    let mut v = v;
    v["current"] = json!(current);
    v["slot"] = json!(crate::system::current_slot());
    v["source"] = json!(c.source);
    v["repo"] = json!(c.repo);
    v["checked_at"] = json!(db::now());
    *last().lock().unwrap() = Some(v.clone());
    v
}

/// Vérification automatique toutes les 6 heures.
pub fn spawn_checker(st: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(90)).await;
        loop {
            if conf(&st).auto_check && !st.cfg.dev_mode {
                let v = check(&st).await;
                if v["available"] == true {
                    let latest = v["latest"].as_str().unwrap_or("").to_string();
                    crate::notify::send(&st, crate::notify::Level::Info, "update",
                        &format!("Mise à jour nasbyoni {latest} disponible"),
                        &format!("Version actuelle : {}. Installez-la dans Paramètres › Mises à jour.", v["current"].as_str().unwrap_or("?")),
                        Some(&format!("update:{latest}")), u64::MAX);
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
        }
    });
}

async fn get_check(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(check(&st).await))
}

/// État de la dernière vérification (léger, pour le badge du bureau)
async fn status(_u: AuthUser) -> Json<Value> {
    Json(last().lock().unwrap().clone().unwrap_or(json!({ "available": false })))
}

async fn get_conf(_a: AdminUser, State(st): State<AppState>) -> Json<Value> {
    let c = conf(&st);
    Json(json!({
        "source": c.source, "repo": c.repo, "has_token": !c.token.is_empty(),
        "prerelease": c.prerelease, "url": c.url, "auto_check": c.auto_check,
    }))
}

#[derive(Deserialize)]
struct ConfIn {
    source: String,
    repo: Option<String>,
    /// "" = ne pas changer, "-" = effacer
    token: Option<String>,
    prerelease: Option<bool>,
    url: Option<String>,
    auto_check: Option<bool>,
}

async fn put_conf(_a: AdminUser, State(st): State<AppState>, Json(c): Json<ConfIn>) -> ApiResult<Json<Value>> {
    if c.source != "github" && c.source != "url" {
        return Err(ApiError::bad("source inconnue"));
    }
    let db = st.db();
    db::set_setting(&db, "update_source", &c.source)?;
    if let Some(r) = c.repo {
        let r = r.trim().trim_start_matches("https://github.com/").trim_end_matches('/').trim_end_matches(".git").to_string();
        db::set_setting(&db, "update_repo", &r)?;
    }
    if let Some(t) = c.token.filter(|t| !t.is_empty()) {
        db::set_setting(&db, "update_token", if t == "-" { "" } else { t.trim() })?;
    }
    if let Some(p) = c.prerelease {
        db::set_setting(&db, "update_prerelease", if p { "1" } else { "0" })?;
    }
    if let Some(u) = c.url.filter(|u| !u.is_empty()) {
        if !u.starts_with("https://") && !u.starts_with("http://") {
            return Err(ApiError::bad("URL invalide"));
        }
        db::set_setting(&db, "update_url", &u)?;
    }
    if let Some(a) = c.auto_check {
        db::set_setting(&db, "update_auto", if a { "1" } else { "0" })?;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ApplyReq {
    /// app (rapide, sans redémarrage) | system (complète, A/B)
    kind: String,
}

async fn apply(_a: AdminUser, State(st): State<AppState>, Json(r): Json<ApplyReq>) -> ApiResult<Json<Value>> {
    // on relit la release côté serveur : l'URL ne vient jamais du navigateur
    let info = check(&st).await;
    if let Some(e) = info["error"].as_str() {
        return Err(ApiError::bad(e.to_string()));
    }
    let key = if r.kind == "app" { "app" } else { "system" };
    let a = &info[key];
    let url = a["url"].as_str().ok_or_else(|| ApiError::bad("cette release ne contient pas ce type de mise à jour"))?.to_string();
    let sha = a["sha256"].as_str().ok_or_else(|| ApiError::bad("somme de contrôle SHA-256 manquante dans la release"))?.to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) || sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad("paramètres de mise à jour invalides"));
    }
    let token = conf(&st).token;
    let version = info["latest"].as_str().unwrap_or("").to_string();
    let cmd_name = if key == "app" { "apply-app" } else { "apply" };
    let title = if key == "app" { format!("Mise à jour rapide vers {version}") } else { format!("Mise à jour du système vers {version}") };
    let job = st.jobs.spawn("update", &title, move |jobs, jid| async move {
        let mut child = tokio::process::Command::new("/usr/lib/nasbyoni/nasbyoni-update")
            .args([cmd_name, &url, &sha])
            .env("NB_GH_TOKEN", token)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let mut lines = BufReader::new(stdout).lines();
        let mut last_line = String::new();
        while let Some(l) = lines.next_line().await? {
            if let Some(rest) = l.strip_prefix("PROGRESS ") {
                let (p, msg) = rest.split_once(' ').unwrap_or((rest, ""));
                jobs.progress(&jid, p.parse().unwrap_or(-1.0), msg);
            } else if !l.trim().is_empty() {
                last_line = l;
            }
        }
        let status = child.wait().await?;
        if !status.success() {
            let mut err = String::new();
            let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err).await;
            anyhow::bail!("échec : {} {}", last_line, err.lines().last().unwrap_or(""));
        }
        Ok(if key == "app" {
            format!("nasbyoni {version} installé. L'interface redémarre, rechargez la page dans quelques secondes.")
        } else {
            format!("nasbyoni {version} installé sur l'autre partition : redémarrez le NAS pour l'utiliser (retour automatique en cas de problème).")
        })
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct RollbackReq {
    kind: String,
}

async fn rollback(_a: AdminUser, Json(r): Json<RollbackReq>) -> ApiResult<Json<Value>> {
    let arg = if r.kind == "app" { "app-rollback" } else { "rollback" };
    crate::cmd::run("/usr/lib/nasbyoni/nasbyoni-update", &[arg]).await?;
    Ok(Json(json!({ "ok": true, "message": if r.kind == "app" { "Version précédente de l'interface restaurée." } else { "Redémarrez pour revenir à la version précédente du système." } })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/update/check", get(get_check))
        .route("/system/update/status", get(status))
        .route("/system/update/config", get(get_conf).put(put_conf))
        .route("/system/update/apply", post(apply))
        .route("/system/update/rollback", post(rollback))
}

#[cfg(test)]
mod tests {
    use super::cmp_versions;
    use std::cmp::Ordering::*;
    #[test]
    fn versions() {
        assert_eq!(cmp_versions("1.0.10", "1.0.9"), Greater);
        assert_eq!(cmp_versions("v1.1.0", "1.1.0"), Equal);
        assert_eq!(cmp_versions("1.2.0", "1.2.0-rc1"), Greater);
        assert_eq!(cmp_versions("1.2.0-rc2", "1.2.0-rc1"), Greater);
        assert_eq!(cmp_versions("2.0", "10.0"), Less);
    }
}
