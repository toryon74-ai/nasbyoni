//! Plusieurs NAS dans une seule interface (comme Proxmox) :
//! - association par code d'invitation (jetons secrets échangés dans les deux sens),
//! - groupes, vue unique (processeur, mémoire, stockage, VM de chaque NAS),
//! - démarrer/arrêter les VM d'un autre NAS, transférer une VM d'un NAS à l'autre (à froid).
//!
//! Les NAS se parlent par leur API (`/api/cluster/peer/...`) avec l'en-tête `X-Cluster-Token`.
//! Ce jeton ne donne accès qu'à ces routes-là, jamais au reste de l'API.

use crate::{
    auth::AdminUser,
    cmd::{self, safe_name},
    db,
    error::{ApiError, ApiResult},
    state::AppState,
    vm_xml::VmConfig,
};
use axum::{
    async_trait,
    body::Body,
    extract::{ConnectInfo, FromRequestParts, Path, Query, State},
    http::request::Parts,
    routing::{delete, get, post, put},
    Json, Router,
};
use futures::TryStreamExt;
use rand::Rng;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

fn sha(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}
fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::thread_rng().fill(&mut b[..]);
    hex::encode(b)
}

pub fn node_id(st: &AppState) -> String {
    let db = st.db();
    if let Some(id) = db::get_setting(&db, "node_id") {
        return id;
    }
    let id = random_hex(8);
    let _ = db::set_setting(&db, "node_id", &id);
    id
}
fn hostname(st: &AppState) -> String {
    db::get_setting(&st.db(), "hostname").unwrap_or_else(|| "nasbyoni".into())
}

#[derive(Serialize, Clone)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(skip)]
    pub token_out: String,
    pub group: String,
    pub added_at: i64,
}

fn peers(st: &AppState) -> Vec<Peer> {
    let db = st.db();
    let Ok(mut s) = db.prepare("SELECT id,name,url,token_out,grp,added_at FROM cluster_peers ORDER BY grp,name") else { return vec![] };
    s.query_map([], |r| Ok(Peer { id: r.get(0)?, name: r.get(1)?, url: r.get(2)?, token_out: r.get(3)?, group: r.get(4)?, added_at: r.get(5)? }))
        .map(|it| it.filter_map(|x| x.ok()).collect())
        .unwrap_or_default()
}
fn peer(st: &AppState, id: &str) -> ApiResult<Peer> {
    peers(st).into_iter().find(|p| p.id == id).ok_or_else(|| ApiError::not_found("NAS inconnu dans le groupe"))
}

fn client(timeout: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout))
        .connect_timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap()
}

async fn call(p: &Peer, method: reqwest::Method, path: &str, body: Option<Value>, timeout: u64) -> anyhow::Result<Value> {
    let mut rq = client(timeout).request(method, format!("{}/api/cluster/peer{}", p.url.trim_end_matches('/'), path)).header("x-cluster-token", &p.token_out);
    if let Some(b) = body {
        rq = rq.json(&b);
    }
    let r = rq.send().await?;
    let code = r.status();
    let v: Value = r.json().await.unwrap_or(json!({}));
    if !code.is_success() {
        anyhow::bail!("{} : {}", p.name, v["error"].as_str().unwrap_or(code.as_str()));
    }
    Ok(v)
}

/// Appel venant d'un autre NAS du groupe.
pub struct ClusterPeer(pub String);

#[async_trait]
impl FromRequestParts<AppState> for ClusterPeer {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let t = parts.headers.get("x-cluster-token").and_then(|h| h.to_str().ok()).filter(|t| t.len() >= 32)
            .ok_or_else(|| ApiError::unauthorized("jeton de groupe manquant"))?;
        let h = sha(t);
        let id: Option<String> = st.db().query_row("SELECT id FROM cluster_peers WHERE token_in_hash=?1", [&h], |r| r.get(0)).optional().ok().flatten();
        id.map(ClusterPeer).ok_or_else(|| ApiError::unauthorized("NAS non reconnu"))
    }
}

// ------------------------------------------------------------------ invitation / association

fn invites() -> &'static std::sync::Mutex<Vec<(String, i64)>> {
    static I: std::sync::OnceLock<std::sync::Mutex<Vec<(String, i64)>>> = std::sync::OnceLock::new();
    I.get_or_init(Default::default)
}

async fn local_ips() -> Vec<String> {
    let out = cmd::run("hostname", &["-I"]).await.unwrap_or_default();
    out.split_whitespace().filter(|ip| !ip.contains(':') && !ip.starts_with("172.17.") && !ip.starts_with("192.168.122.")).map(String::from).collect()
}
fn port(st: &AppState) -> u16 {
    st.cfg.listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(80)
}

async fn invite(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let code: String = rand::thread_rng().sample_iter(&rand::distributions::Alphanumeric).take(10).map(|c| (c as char).to_ascii_uppercase()).collect();
    let exp = db::now() + 15 * 60;
    {
        let mut i = invites().lock().unwrap();
        i.retain(|(_, e)| *e > db::now());
        i.push((code.clone(), exp));
    }
    let p = port(&st);
    let addrs: Vec<String> = local_ips().await.into_iter().map(|ip| if p == 80 { format!("http://{ip}") } else { format!("http://{ip}:{p}") }).collect();
    Ok(Json(json!({ "code": code, "expires_at": exp, "addresses": addrs, "name": hostname(&st) })))
}

#[derive(Deserialize)]
struct JoinReq {
    url: String,
    code: String,
}

/// Ce NAS rejoint celui qui a donné le code.
async fn join(_a: AdminUser, State(st): State<AppState>, Json(r): Json<JoinReq>) -> ApiResult<Json<Value>> {
    let mut url = r.url.trim().trim_end_matches('/').to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        url = format!("http://{url}");
    }
    let parsed = reqwest::Url::parse(&url).map_err(|_| ApiError::bad("adresse invalide"))?;
    if parsed.host_str().is_none() {
        return Err(ApiError::bad("adresse invalide"));
    }
    let mine = node_id(&st);
    let token_for_them = random_hex(32);
    let res = client(15)
        .post(format!("{url}/api/cluster/peer/join"))
        .json(&json!({ "code": r.code.trim().to_uppercase(), "id": mine, "name": hostname(&st), "port": port(&st), "token": token_for_them }))
        .send()
        .await
        .map_err(|e| ApiError::bad(format!("NAS injoignable : {e}")))?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(json!({}));
    if !ok {
        return Err(ApiError::bad(v["error"].as_str().unwrap_or("association refusée").to_string()));
    }
    let (pid, pname, ptoken) = (v["id"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or("NAS"), v["token"].as_str().unwrap_or(""));
    if pid.is_empty() || ptoken.len() < 32 || pid == mine {
        return Err(ApiError::bad("réponse invalide du NAS"));
    }
    st.db().execute(
        "INSERT INTO cluster_peers(id,name,url,token_out,token_in_hash,grp,added_at) VALUES(?1,?2,?3,?4,?5,'',?6)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, url=excluded.url, token_out=excluded.token_out, token_in_hash=excluded.token_in_hash",
        params![pid, pname, url, ptoken, sha(&token_for_them), db::now()],
    )?;
    Ok(Json(json!({ "ok": true, "id": pid, "name": pname })))
}

#[derive(Deserialize)]
struct PeerJoin {
    code: String,
    id: String,
    name: String,
    port: u16,
    token: String,
}

/// Reçu par le NAS qui a créé l'invitation (sans compte : protégé par le code à usage unique).
async fn peer_join(State(st): State<AppState>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(j): Json<PeerJoin>) -> ApiResult<Json<Value>> {
    let keys = vec![format!("ip:{}", addr.ip()), "cluster-join".to_string()];
    crate::auth::check_locked(&keys)?;
    let valid = {
        let mut i = invites().lock().unwrap();
        i.retain(|(_, e)| *e > db::now());
        let pos = i.iter().position(|(c, _)| c == &j.code);
        pos.map(|p| i.remove(p)).is_some()
    };
    if !valid {
        crate::auth::record_fail(&keys);
        return Err(ApiError::forbidden("code d'invitation invalide ou expiré"));
    }
    if j.token.len() < 32 || j.id.len() < 8 || !j.id.chars().all(|c| c.is_ascii_hexdigit()) || j.id == node_id(&st) {
        return Err(ApiError::bad("demande invalide"));
    }
    let name: String = j.name.chars().filter(|c| c.is_alphanumeric() || "-_. ".contains(*c)).take(40).collect();
    let ip = match addr.ip() { std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped().map(|v| v.to_string()).unwrap_or_else(|| format!("[{v6}]")), v4 => v4.to_string() };
    let url = if j.port == 80 { format!("http://{ip}") } else { format!("http://{ip}:{}", j.port) };
    let token_for_them = random_hex(32);
    st.db().execute(
        "INSERT INTO cluster_peers(id,name,url,token_out,token_in_hash,grp,added_at) VALUES(?1,?2,?3,?4,?5,'',?6)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, url=excluded.url, token_out=excluded.token_out, token_in_hash=excluded.token_in_hash",
        params![j.id, name, url, j.token, sha(&token_for_them), db::now()],
    )?;
    crate::notify::send(&st, crate::notify::Level::Info, "cluster", "Nouveau NAS associé", &format!("{name} ({url}) fait maintenant partie du groupe."), None, 0);
    Ok(Json(json!({ "id": node_id(&st), "name": hostname(&st), "token": token_for_them })))
}

async fn peer_leave(ClusterPeer(id): ClusterPeer, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    st.db().execute("DELETE FROM cluster_peers WHERE id=?1", [id])?;
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ état

async fn vm_list(st: &AppState) -> Vec<Value> {
    let names = crate::vm::virsh(&["list", "--all", "--name"]).await.unwrap_or_default();
    let mut v = vec![];
    for n in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let cfg = crate::vm::load_cfg_pub(st, n).ok().flatten();
        v.push(json!({
            "name": n, "state": crate::vm::state_of(n).await, "managed": cfg.is_some(),
            "vcpus": cfg.as_ref().map(|c| c.vcpus()), "memory_mb": cfg.as_ref().map(|c| c.memory_mb),
            "os_type": cfg.as_ref().map(|c| c.os_type.clone()),
            "disk_gb": cfg.as_ref().map(|c| c.disks.iter().map(|d| d.size_gb).sum::<u64>()),
        }));
    }
    v
}

async fn status_of(st: &AppState) -> Value {
    let s = st.stats.lock().unwrap().clone();
    let mut pools = vec![];
    for p in crate::storage::load_pools(st) {
        let out = cmd::run("df", &["-B1", "--output=size,used", &p.mountpoint]).await.unwrap_or_default();
        let n: Vec<u64> = out.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        pools.push(json!({ "name": p.name, "size": n.first(), "used": n.get(1) }));
    }
    let out = cmd::run("df", &["-B1", "--output=size,used,avail", &st.cfg.data_root]).await.unwrap_or_default();
    let n: Vec<u64> = out.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let vm_free = cmd::run("df", &["-B1", "--output=avail", &st.cfg.vm_dir]).await.ok()
        .and_then(|o| o.lines().nth(1).and_then(|l| l.trim().parse::<u64>().ok()));
    let apps: i64 = st.db().query_row("SELECT COUNT(*) FROM apps", [], |r| r.get(0)).unwrap_or(0);
    json!({
        "id": node_id(st), "name": hostname(st), "version": crate::system::os_version(),
        "cpu": s.cpu_percent, "cores": s.cpu_cores.len(), "mem_total": s.mem_total, "mem_used": s.mem_used,
        "uptime": s.uptime, "temp": s.temps.iter().map(|t| t.1).fold(0f32, f32::max),
        "data": { "size": n.first(), "used": n.get(1), "avail": n.get(2) }, "pools": pools,
        "vms": vm_list(st).await, "vm_free": vm_free, "apps": apps,
    })
}

async fn peer_status(ClusterPeer(_): ClusterPeer, State(st): State<AppState>) -> Json<Value> {
    Json(status_of(&st).await)
}

async fn overview(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let me = status_of(&st).await;
    let ps = peers(&st);
    let futs = ps.iter().map(|p| async move {
        let r = call(p, reqwest::Method::GET, "/status", None, 6).await;
        let mut v = json!({ "id": p.id, "name": p.name, "url": p.url, "group": p.group, "added_at": p.added_at });
        match r {
            Ok(s) => { v["online"] = json!(true); v["status"] = s; }
            Err(e) => { v["online"] = json!(false); v["error"] = json!(e.to_string()); }
        }
        v
    });
    let list = futures::future::join_all(futs).await;
    let mut groups: Vec<String> = ps.iter().map(|p| p.group.clone()).filter(|g| !g.is_empty()).collect();
    groups.sort();
    groups.dedup();
    let my_group = db::get_setting(&st.db(), "cluster_my_group").unwrap_or_default();
    Ok(Json(json!({ "me": me, "my_group": my_group, "peers": list, "groups": groups })))
}

#[derive(Deserialize)]
struct PeerPatch {
    name: Option<String>,
    group: Option<String>,
    url: Option<String>,
}
async fn patch_peer(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>, Json(p): Json<PeerPatch>) -> ApiResult<Json<Value>> {
    let clean = |s: &str| s.chars().filter(|c| c.is_alphanumeric() || "-_. ".contains(*c)).take(40).collect::<String>().trim().to_string();
    if id == "me" {
        if let Some(g) = p.group {
            db::set_setting(&st.db(), "cluster_my_group", &clean(&g))?;
        }
        return Ok(Json(json!({ "ok": true })));
    }
    let _ = peer(&st, &id)?;
    let db = st.db();
    if let Some(n) = p.name.filter(|n| !n.trim().is_empty()) {
        db.execute("UPDATE cluster_peers SET name=?1 WHERE id=?2", params![clean(&n), id])?;
    }
    if let Some(g) = p.group {
        db.execute("UPDATE cluster_peers SET grp=?1 WHERE id=?2", params![clean(&g), id])?;
    }
    if let Some(u) = p.url {
        let u = u.trim().trim_end_matches('/').to_string();
        if reqwest::Url::parse(&u).map(|x| x.scheme() == "http" || x.scheme() == "https").unwrap_or(false) {
            db.execute("UPDATE cluster_peers SET url=?1 WHERE id=?2", params![u, id])?;
        } else {
            return Err(ApiError::bad("adresse invalide"));
        }
    }
    Ok(Json(json!({ "ok": true })))
}

async fn remove_peer(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = peer(&st, &id)?;
    let _ = call(&p, reqwest::Method::DELETE, "/leave", None, 5).await;
    st.db().execute("DELETE FROM cluster_peers WHERE id=?1", [id])?;
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ VM à distance

#[derive(Deserialize, Serialize)]
struct VmAction {
    action: String,
}

async fn local_vm_action(name: &str, action: &str) -> ApiResult<()> {
    let name = safe_name(name)?;
    let a = match action { "start" => "start", "shutdown" => "shutdown", "destroy" => "destroy", "reboot" => "reboot", _ => return Err(ApiError::bad("action inconnue")) };
    crate::vm::virsh(&[a, &name]).await?;
    Ok(())
}

async fn peer_vm_action(ClusterPeer(_): ClusterPeer, Path(name): Path<String>, Json(a): Json<VmAction>) -> ApiResult<Json<Value>> {
    local_vm_action(&name, &a.action).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn remote_vm_action(_a: AdminUser, State(st): State<AppState>, Path((id, name)): Path<(String, String)>, Json(a): Json<VmAction>) -> ApiResult<Json<Value>> {
    let p = peer(&st, &id)?;
    call(&p, reqwest::Method::POST, &format!("/vms/{}/action", safe_name(&name)?), Some(json!(a)), 60).await.map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ transfert de VM

#[derive(Deserialize, Serialize, Clone)]
struct MigrateReq {
    /// NAS de destination
    target: String,
    /// déplacer (supprime l'original après réussite) ou copier
    #[serde(default = "yes")]
    remove_source: bool,
    /// éteindre la VM si elle tourne
    #[serde(default)]
    shutdown: bool,
}
fn yes() -> bool { true }

fn safe_file(f: &str) -> ApiResult<String> {
    if f.is_empty() || f.len() > 100 || f.starts_with('.') || !f.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(ApiError::bad("nom de fichier invalide"));
    }
    Ok(f.to_string())
}

/// Déplace / copie une VM de ce NAS vers un autre (à froid : la VM est arrêtée pendant le transfert).
async fn migrate_local(st: AppState, jobs: crate::jobs::Jobs, jid: String, name: String, r: MigrateReq) -> anyhow::Result<String> {
    let p = peer(&st, &r.target).map_err(|e| anyhow::anyhow!(e.message))?;
    let mut c = crate::vm::load_cfg_pub(&st, &name).map_err(|e| anyhow::anyhow!(e.message))?
        .ok_or_else(|| anyhow::anyhow!("seules les VM créées avec nasbyoni peuvent être transférées"))?;
    if c.disks.iter().any(|d| d.passthrough) {
        anyhow::bail!("cette VM utilise un disque physique : il ne peut pas être transféré");
    }
    // la destination doit avoir la place
    let total: u64 = c.disks.iter().filter_map(|d| std::fs::metadata(&d.path).ok()).map(|m| { use std::os::unix::fs::MetadataExt; m.blocks() * 512 }).sum();
    let s = call(&p, reqwest::Method::GET, "/status", None, 10).await?;
    if let Some(free) = s["vm_free"].as_u64() {
        if free < total + 2 * 1024 * 1024 * 1024 {
            anyhow::bail!("pas assez de place sur {} ({} Go libres, {} Go nécessaires)", p.name, free >> 30, (total >> 30) + 2);
        }
    }
    if s["vms"].as_array().map(|v| v.iter().any(|x| x["name"].as_str() == Some(&name))).unwrap_or(false) {
        anyhow::bail!("une VM « {name} » existe déjà sur {}", p.name);
    }
    let state = crate::vm::state_of(&name).await;
    if state == "running" || state == "paused" {
        if !r.shutdown {
            anyhow::bail!("la VM est allumée : arrêtez-la, ou cochez « éteindre la VM »");
        }
        jobs.progress(&jid, 1.0, "arrêt de la VM");
        let _ = crate::vm::virsh(&["shutdown", &name]).await;
        let mut off = false;
        for _ in 0..60 {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            if crate::vm::state_of(&name).await != "running" { off = true; break; }
        }
        if !off {
            let _ = crate::vm::virsh(&["destroy", &name]).await;
        }
    }
    let sent = Arc::new(AtomicU64::new(0));
    let mut files = vec![];
    for (i, d) in c.disks.iter().enumerate() {
        let ext = std::path::Path::new(&d.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| d.format.clone());
        let fname = format!("disk{i}.{ext}");
        let f = tokio::fs::File::open(&d.path).await?;
        let sent2 = sent.clone();
        let total2 = total.max(1);
        let jobs2 = jobs.clone();
        let jid2 = jid.clone();
        let label = format!("envoi vers {}", p.name);
        let stream = tokio_util::io::ReaderStream::with_capacity(f, 1 << 20).inspect_ok(move |b| {
            let n = sent2.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
            if n % (64 << 20) < b.len() as u64 {
                jobs2.progress(&jid2, (n as f32 / total2 as f32 * 95.0).min(95.0), &label);
            }
        });
        let res = reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(10)).build()?
            .put(format!("{}/api/cluster/peer/vm-upload?vm={}&file={}", p.url, name, fname))
            .header("x-cluster-token", &p.token_out)
            .body(reqwest::Body::wrap_stream(stream))
            .send()
            .await?;
        if !res.status().is_success() {
            let v: Value = res.json().await.unwrap_or(json!({}));
            anyhow::bail!("envoi du disque refusé : {}", v["error"].as_str().unwrap_or("erreur"));
        }
        files.push(fname);
    }
    jobs.progress(&jid, 97.0, "création de la VM sur la destination");
    if !r.remove_source {
        // une copie ne doit pas avoir la même adresse réseau que l'original
        for n in c.nics.iter_mut() {
            n.mac = crate::vm_xml::random_mac();
        }
    }
    call(&p, reqwest::Method::POST, "/vm-define", Some(json!({ "config": c, "files": files })), 120).await?;
    if r.remove_source {
        let _ = crate::vm::virsh(&["undefine", "--nvram", "--snapshots-metadata", &name]).await;
        let _ = crate::vm::virsh(&["undefine", &name]).await;
        for d in &c.disks {
            let _ = std::fs::remove_file(&d.path);
        }
        let dir = format!("{}/{}", st.cfg.vm_dir, name);
        let _ = std::fs::remove_dir(&dir);
        st.db().execute("DELETE FROM vms WHERE name=?1", [&name])?;
        Ok(format!("{name} déplacée sur {}", p.name))
    } else {
        Ok(format!("{name} copiée sur {}", p.name))
    }
}

async fn migrate(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<MigrateReq>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let p = peer(&st, &r.target)?;
    let st2 = st.clone();
    let title = format!("{} de {name} vers {}", if r.remove_source { "Déplacement" } else { "Copie" }, p.name);
    let job = st.jobs.spawn("vm", &title, move |jobs, jid| migrate_local(st2, jobs, jid, name, r));
    Ok(Json(json!({ "job": job })))
}

/// Demande à un autre NAS d'envoyer une de ses VM (vers ce NAS ou un troisième).
async fn remote_migrate(_a: AdminUser, State(st): State<AppState>, Path((id, name)): Path<(String, String)>, Json(mut r): Json<MigrateReq>) -> ApiResult<Json<Value>> {
    let p = peer(&st, &id)?;
    if r.target == "me" {
        r.target = node_id(&st);
    }
    let v = call(&p, reqwest::Method::POST, &format!("/vms/{}/migrate", safe_name(&name)?), Some(json!(r)), 30).await.map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(Json(json!({ "ok": true, "remote_job": v["job"], "on": p.name })))
}

async fn peer_migrate(ClusterPeer(_): ClusterPeer, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<MigrateReq>) -> ApiResult<Json<Value>> {
    migrate(AdminUser(crate::auth::AuthUser { id: 0, username: "groupe".into(), role: "admin".into(), lang: "fr".into(), totp_enabled: false }), State(st), Path(name), Json(r)).await
}

#[derive(Deserialize)]
struct UploadQ {
    vm: String,
    file: String,
}

/// Réception d'un disque de VM envoyé par un autre NAS du groupe.
async fn peer_upload(ClusterPeer(_): ClusterPeer, State(st): State<AppState>, Query(q): Query<UploadQ>, body: Body) -> ApiResult<Json<Value>> {
    let vm = safe_name(&q.vm)?;
    let file = safe_file(&q.file)?;
    if crate::vm::virsh(&["dominfo", &vm]).await.is_ok() {
        return Err(ApiError::bad(format!("une VM « {vm} » existe déjà ici")));
    }
    let dir = std::path::PathBuf::from(format!("{}/{}", st.cfg.vm_dir, vm));
    tokio::fs::create_dir_all(&dir).await?;
    let tmp = dir.join(format!(".{file}.part"));
    let mut f = tokio::fs::File::create(&tmp).await?;
    let mut s = body.into_data_stream();
    while let Some(chunk) = s.try_next().await.map_err(|e| ApiError::bad(e.to_string()))? {
        f.write_all(&chunk).await?;
    }
    f.flush().await?;
    tokio::fs::rename(&tmp, dir.join(&file)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct DefineReq {
    config: VmConfig,
    files: Vec<String>,
}

async fn peer_define(ClusterPeer(_): ClusterPeer, State(st): State<AppState>, Json(d): Json<DefineReq>) -> ApiResult<Json<Value>> {
    let mut c = d.config;
    c.name = safe_name(&c.name)?;
    if d.files.len() != c.disks.len() {
        return Err(ApiError::bad("disques manquants"));
    }
    let dir = format!("{}/{}", st.cfg.vm_dir, c.name);
    for (disk, f) in c.disks.iter_mut().zip(d.files.iter()) {
        let f = safe_file(f)?;
        let p = format!("{dir}/{f}");
        if !std::path::Path::new(&p).exists() {
            return Err(ApiError::bad(format!("disque {f} pas reçu")));
        }
        disk.path = p;
    }
    // ce qui dépend du matériel de l'autre NAS est retiré
    for cd in c.cdroms.iter_mut() {
        if cd.iso.as_ref().is_some_and(|i| !std::path::Path::new(i).exists()) {
            cd.iso = None;
        }
    }
    c.usb.clear();
    c.pci.clear();
    for n in c.nics.iter_mut() {
        if n.mode == "bridged" && !std::path::Path::new(&format!("/sys/class/net/{}", n.bridge)).exists() {
            n.mode = "nat".into();
            n.network = "default".into();
        }
    }
    crate::vm::save_cfg_pub(&st, &c)?;
    crate::vm::ensure_networks_pub(&c).await;
    crate::vm::define_pub(&st, &c).await.map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/cluster", get(overview))
        .route("/cluster/invite", post(invite))
        .route("/cluster/join", post(join))
        .route("/cluster/peers/:id", put(patch_peer).delete(remove_peer))
        .route("/cluster/peers/:id/vms/:name/action", post(remote_vm_action))
        .route("/cluster/peers/:id/vms/:name/migrate", post(remote_migrate))
        .route("/cluster/vms/:name/migrate", post(migrate))
        // entre NAS (jeton de groupe)
        .route("/cluster/peer/join", post(peer_join))
        .route("/cluster/peer/leave", delete(peer_leave))
        .route("/cluster/peer/status", get(peer_status))
        .route("/cluster/peer/vms/:name/action", post(peer_vm_action))
        .route("/cluster/peer/vms/:name/migrate", post(peer_migrate))
        .route("/cluster/peer/vm-upload", put(peer_upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/cluster/peer/vm-define", post(peer_define))
}
