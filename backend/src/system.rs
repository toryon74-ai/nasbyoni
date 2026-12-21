//! Infos système, statistiques temps réel, alimentation, nom d'hôte, fuseau horaire,
//! journaux, services et mises à jour A/B.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd, db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Query, State},
    routing::{get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;

#[derive(Clone, Default, Serialize)]
pub struct Sample {
    pub t: i64,
    pub cpu: f32,
    pub mem: f32,
    pub rx: u64,
    pub tx: u64,
    pub temp: f32,
    pub power: f32,
    pub disk_r: u64,
    pub disk_w: u64,
}

#[derive(Clone, Default, Serialize)]
pub struct IoRate {
    pub name: String,
    pub read: u64,
    pub write: u64,
}

#[derive(Clone, Default, Serialize)]
pub struct StatsSnapshot {
    pub cpu_percent: f32,
    pub cpu_cores: Vec<f32>,
    pub load: [f32; 3],
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_cached: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub net_rx_rate: u64,
    pub net_tx_rate: u64,
    pub temps: Vec<(String, f32)>,
    pub uptime: u64,
    pub history: VecDeque<Sample>,
    /// fréquence actuelle de chaque cœur (MHz)
    pub cpu_mhz: Vec<f32>,
    pub cpu_temp: Option<f32>,
    /// consommation du processeur (Intel/AMD RAPL), en watts
    pub power_w: Option<f32>,
    pub disks_io: Vec<IoRate>,
    pub ifaces: Vec<IoRate>,
    #[serde(skip)]
    prev_disk: std::collections::HashMap<String, (u64, u64)>,
    #[serde(skip)]
    prev_if: std::collections::HashMap<String, (u64, u64)>,
    #[serde(skip)]
    prev_energy: (u64, i64),
    #[serde(skip)]
    prev_cpu: Vec<(u64, u64)>,
    #[serde(skip)]
    prev_net: (u64, u64, i64),
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn cpu_times() -> Vec<(u64, u64)> {
    // (idle, total) pour "cpu" puis chaque cœur
    read("/proc/stat")
        .lines()
        .filter(|l| l.starts_with("cpu"))
        .map(|l| {
            let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            let idle = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
            (idle, v.iter().sum())
        })
        .collect()
}

fn net_totals() -> (u64, u64) {
    let mut rx = 0;
    let mut tx = 0;
    for l in read("/proc/net/dev").lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        let name = name.trim();
        // on ne compte que les cartes physiques / bridge principal
        if name == "lo" || name.starts_with("veth") || name.starts_with("docker") || name.starts_with("vnet")
            || name.starts_with("virbr") || name.starts_with("br-") || name.starts_with("tap")
        {
            continue;
        }
        if name.starts_with("br0") {
            continue; // le trafic est déjà compté sur l'interface physique
        }
        let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        rx += v.first().copied().unwrap_or(0);
        tx += v.get(8).copied().unwrap_or(0);
    }
    (rx, tx)
}

fn meminfo() -> std::collections::HashMap<String, u64> {
    read("/proc/meminfo")
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let n: u64 = v.trim().split_whitespace().next()?.parse().ok()?;
            Some((k.to_string(), n * 1024))
        })
        .collect()
}

pub fn temperatures() -> Vec<(String, f32)> {
    let mut out = vec![];
    if let Ok(dir) = std::fs::read_dir("/sys/class/hwmon") {
        for h in dir.flatten() {
            let p = h.path();
            let name = read(&format!("{}/name", p.display())).trim().to_string();
            if let Ok(files) = std::fs::read_dir(&p) {
                for f in files.flatten() {
                    let fname = f.file_name().to_string_lossy().to_string();
                    if fname.starts_with("temp") && fname.ends_with("_input") {
                        let v: f32 = read(&f.path().to_string_lossy()).trim().parse().unwrap_or(0.0);
                        let label_file = f.path().to_string_lossy().replace("_input", "_label");
                        let label = read(&label_file).trim().to_string();
                        let label = if label.is_empty() { name.clone() } else { format!("{name} {label}") };
                        if v > 0.0 {
                            out.push((label, v / 1000.0));
                        }
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.truncate(16);
    out
}

fn sample(s: &mut StatsSnapshot) {
    let cur = cpu_times();
    if s.prev_cpu.len() == cur.len() {
        let pct: Vec<f32> = cur
            .iter()
            .zip(&s.prev_cpu)
            .map(|((i, t), (pi, pt))| {
                let dt = t.saturating_sub(*pt) as f32;
                let di = i.saturating_sub(*pi) as f32;
                if dt > 0.0 { ((dt - di) / dt * 100.0).clamp(0.0, 100.0) } else { 0.0 }
            })
            .collect();
        s.cpu_percent = pct.first().copied().unwrap_or(0.0);
        s.cpu_cores = pct.into_iter().skip(1).collect();
    }
    s.prev_cpu = cur;

    let m = meminfo();
    let g = |k: &str| m.get(k).copied().unwrap_or(0);
    s.mem_total = g("MemTotal");
    s.mem_used = g("MemTotal").saturating_sub(g("MemAvailable"));
    s.mem_cached = g("Cached") + g("Buffers");
    s.swap_total = g("SwapTotal");
    s.swap_used = g("SwapTotal").saturating_sub(g("SwapFree"));

    let now_ms = chrono::Utc::now().timestamp_millis();
    let (rx, tx) = net_totals();
    let (prx, ptx, pt) = s.prev_net;
    if pt > 0 {
        let dt = ((now_ms - pt) as f64 / 1000.0).max(0.1);
        s.net_rx_rate = (rx.saturating_sub(prx) as f64 / dt) as u64;
        s.net_tx_rate = (tx.saturating_sub(ptx) as f64 / dt) as u64;
    }
    s.prev_net = (rx, tx, now_ms);

    let la: Vec<f32> = read("/proc/loadavg").split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    s.load = [la.first().copied().unwrap_or(0.0), la.get(1).copied().unwrap_or(0.0), la.get(2).copied().unwrap_or(0.0)];
    s.uptime = read("/proc/uptime").split('.').next().and_then(|x| x.parse().ok()).unwrap_or(0);
    s.temps = temperatures();

    let dt = ((now_ms - pt) as f64 / 1000.0).max(0.1);
    // fréquences
    s.cpu_mhz = (0..s.cpu_cores.len().max(1))
        .filter_map(|i| read(&format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")).trim().parse::<f32>().ok().map(|k| k / 1000.0))
        .collect();
    // température CPU
    s.cpu_temp = crate::hardware::cpu_temp(&crate::hardware::sensors()).map(|v| v as f32);
    // consommation RAPL
    let energy: u64 = std::fs::read_dir("/sys/class/powercap")
        .map(|d| d.flatten()
            .filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.matches(':').count() == 1 && (n.starts_with("intel-rapl") || n.starts_with("amd-rapl")) })
            .filter_map(|e| read(&format!("{}/energy_uj", e.path().display())).trim().parse::<u64>().ok())
            .sum())
        .unwrap_or(0);
    let (pe, pet) = s.prev_energy;
    s.power_w = if energy > 0 && pet > 0 && energy >= pe {
        Some(((energy - pe) as f64 / 1e6 / (((now_ms - pet) as f64) / 1000.0).max(0.1)) as f32)
    } else { s.power_w };
    s.prev_energy = (energy, now_ms);
    // E/S disques (/proc/diskstats : secteurs de 512 octets)
    let mut disks = vec![];
    for l in read("/proc/diskstats").lines() {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() < 10 { continue; }
        let name = c[2];
        let whole = (name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd")) && !name.chars().last().unwrap_or('a').is_ascii_digit()
            || (name.starts_with("nvme") && !name.contains('p'))
            || name.starts_with("md");
        if !whole { continue; }
        let r = c[5].parse::<u64>().unwrap_or(0) * 512;
        let w = c[9].parse::<u64>().unwrap_or(0) * 512;
        let (pr, pw) = s.prev_disk.get(name).copied().unwrap_or((r, w));
        disks.push(IoRate { name: name.into(), read: ((r.saturating_sub(pr)) as f64 / dt) as u64, write: ((w.saturating_sub(pw)) as f64 / dt) as u64 });
        s.prev_disk.insert(name.into(), (r, w));
    }
    s.disks_io = disks;
    // débit par interface
    let mut ifs = vec![];
    for l in read("/proc/net/dev").lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        let name = name.trim();
        if name == "lo" || name.starts_with("veth") { continue; }
        let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let (rx, tx) = (v.first().copied().unwrap_or(0), v.get(8).copied().unwrap_or(0));
        let (prx, ptx) = s.prev_if.get(name).copied().unwrap_or((rx, tx));
        ifs.push(IoRate { name: name.into(), read: ((rx.saturating_sub(prx)) as f64 / dt) as u64, write: ((tx.saturating_sub(ptx)) as f64 / dt) as u64 });
        s.prev_if.insert(name.into(), (rx, tx));
    }
    s.ifaces = ifs;

    let mem_pct = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 * 100.0 } else { 0.0 };
    let disk_r = s.disks_io.iter().filter(|d| !d.name.starts_with("md")).map(|d| d.read).sum();
    let disk_w = s.disks_io.iter().filter(|d| !d.name.starts_with("md")).map(|d| d.write).sum();
    s.history.push_back(Sample {
        t: now_ms, cpu: s.cpu_percent, mem: mem_pct, rx: s.net_rx_rate, tx: s.net_tx_rate,
        temp: s.cpu_temp.unwrap_or(0.0), power: s.power_w.unwrap_or(0.0), disk_r, disk_w,
    });
    while s.history.len() > 90 {
        s.history.pop_front();
    }
}

pub fn spawn_stats_sampler(st: AppState) {
    tokio::spawn(async move {
        loop {
            {
                let mut s = st.stats.lock().unwrap();
                sample(&mut s);
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

async fn stats(_u: AuthUser, State(st): State<AppState>) -> Json<StatsSnapshot> {
    Json(st.stats.lock().unwrap().clone())
}

pub fn current_slot() -> String {
    let cmdline = read("/proc/cmdline");
    for p in cmdline.split_whitespace() {
        if let Some(s) = p.strip_prefix("nasbyoni.slot=") {
            return s.to_string();
        }
    }
    "A".into()
}

pub fn os_version() -> String {
    let r = read("/etc/nasbyoni-release");
    for l in r.lines() {
        if let Some(v) = l.strip_prefix("VERSION=") {
            return v.trim_matches('"').to_string();
        }
    }
    env!("CARGO_PKG_VERSION").to_string()
}

async fn info(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let cpuinfo = read("/proc/cpuinfo");
    let model = cpuinfo
        .lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':'))
        .map(|x| x.1.trim().to_string())
        .unwrap_or_else(|| "CPU".into());
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let kernel = cmd::run("uname", &["-r"]).await.unwrap_or_default().trim().to_string();
    let hostname = db::get_setting(&st.db(), "hostname")
        .unwrap_or_else(|| read("/etc/hostname").trim().to_string());
    let ips = crate::network::primary_ips().await;
    let kvm = std::path::Path::new("/dev/kvm").exists();
    let iommu = std::fs::read_dir("/sys/kernel/iommu_groups").map(|d| d.count() > 0).unwrap_or(false);
    let mem = meminfo().get("MemTotal").copied().unwrap_or(0);
    let tz = cmd::run("timedatectl", &["show", "-p", "Timezone", "--value"]).await.unwrap_or_default();
    Ok(Json(json!({
        "hostname": hostname,
        "os": "nasbyoni",
        "version": os_version(),
        "base": "Debian 13 (trixie)",
        "kernel": kernel,
        "cpu_model": model,
        "cpu_threads": threads,
        "mem_total": mem,
        "ips": ips,
        "kvm": kvm,
        "iommu": iommu,
        "slot": current_slot(),
        "timezone": tz.trim(),
        "arch": std::env::consts::ARCH,
    })))
}

#[derive(Deserialize)]
struct Power {
    action: String,
}

async fn power(_a: AdminUser, Json(p): Json<Power>) -> ApiResult<Json<Value>> {
    let arg = match p.action.as_str() {
        "reboot" => "reboot",
        "shutdown" => "poweroff",
        _ => return Err(ApiError::bad("action inconnue")),
    };
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let _ = cmd::run("systemctl", &[arg]).await;
    });
    Ok(Json(json!({ "ok": true })))
}

pub async fn set_hostname(st: &AppState, h: &str) -> ApiResult<()> {
    let ok = !h.is_empty()
        && h.len() <= 63
        && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !h.starts_with('-');
    if !ok {
        return Err(ApiError::bad("nom invalide (lettres, chiffres et tirets)"));
    }
    db::set_setting(&st.db(), "hostname", h)?;
    if !st.cfg.dev_mode {
        cmd::run("hostnamectl", &["set-hostname", h]).await?;
        let hosts = read("/etc/hosts");
        let mut lines: Vec<String> = hosts.lines().filter(|l| !l.starts_with("127.0.1.1")).map(String::from).collect();
        lines.insert(1.min(lines.len()), format!("127.0.1.1\t{h}"));
        let _ = std::fs::write("/etc/hosts", lines.join("\n") + "\n");
        let _ = cmd::run("systemctl", &["restart", "avahi-daemon"]).await;
        let _ = crate::shares::apply(st).await;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Hostname {
    hostname: String,
}

async fn put_hostname(_a: AdminUser, State(st): State<AppState>, Json(h): Json<Hostname>) -> ApiResult<Json<Value>> {
    set_hostname(&st, &h.hostname).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn set_timezone(st: &AppState, tz: &str) -> ApiResult<()> {
    if !tz.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c)) {
        return Err(ApiError::bad("fuseau invalide"));
    }
    if !st.cfg.dev_mode {
        cmd::run("timedatectl", &["set-timezone", tz]).await?;
    }
    db::set_setting(&st.db(), "timezone", tz)?;
    Ok(())
}

#[derive(Deserialize)]
struct Tz {
    timezone: String,
}

async fn put_timezone(_a: AdminUser, State(st): State<AppState>, Json(t): Json<Tz>) -> ApiResult<Json<Value>> {
    set_timezone(&st, &t.timezone).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn timezones(_u: AuthUser) -> ApiResult<Json<Vec<String>>> {
    let out = cmd::run("timedatectl", &["list-timezones"]).await.unwrap_or_else(|_| "Europe/Paris\nUTC".into());
    Ok(Json(out.lines().map(String::from).collect()))
}

#[derive(Deserialize)]
struct LogQ {
    unit: Option<String>,
    lines: Option<u32>,
}

async fn logs(_a: AdminUser, Query(q): Query<LogQ>) -> ApiResult<Json<Value>> {
    let n = q.lines.unwrap_or(300).min(5000).to_string();
    let mut args = vec!["--no-pager", "-o", "short-iso", "-n", &n];
    let unit;
    if let Some(u) = &q.unit {
        if !u.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c)) {
            return Err(ApiError::bad("unité invalide"));
        }
        unit = u.clone();
        args.push("-u");
        args.push(&unit);
    }
    let out = cmd::run("journalctl", &args).await.unwrap_or_else(|e| e.to_string());
    Ok(Json(json!({ "text": out })))
}

const SERVICES: &[(&str, &str)] = &[
    ("smbd", "Partage SMB (Windows / Mac)"),
    ("nfs-server", "Partage NFS"),
    ("nasbyoni-webdav", "WebDAV"),
    ("vsftpd", "FTP"),
    ("ssh", "SSH / SFTP"),
    ("docker", "Docker"),
    ("libvirtd", "Machines virtuelles"),
    ("avahi-daemon", "Découverte réseau (.local)"),
    ("wsdd", "Découverte Windows"),
];

pub async fn service_active(name: &str) -> bool {
    cmd::try_run("systemctl", &["is-active", "--quiet", name]).await.0 == 0
}

async fn services(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let mut v = vec![];
    for (n, label) in SERVICES {
        let active = service_active(n).await;
        let enabled = cmd::try_run("systemctl", &["is-enabled", "--quiet", n]).await.0 == 0;
        v.push(json!({ "name": n, "label": label, "active": active, "enabled": enabled }));
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SvcAction {
    name: String,
    action: String,
}

async fn service_action(_a: AdminUser, State(st): State<AppState>, Json(s): Json<SvcAction>) -> ApiResult<Json<Value>> {
    if !SERVICES.iter().any(|(n, _)| *n == s.name) {
        return Err(ApiError::bad("service inconnu"));
    }
    match s.action.as_str() {
        "enable" => cmd::run("systemctl", &["enable", "--now", &s.name]).await?,
        "disable" => cmd::run("systemctl", &["disable", "--now", &s.name]).await?,
        "restart" => cmd::run("systemctl", &["restart", &s.name]).await?,
        _ => return Err(ApiError::bad("action inconnue")),
    };
    crate::firewall::apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- préférences d'affichage (globales)

const UI_KEYS: &[&str] = &["wallpaper", "theme", "accent", "lang", "widgets", "dock"];

async fn get_settings(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let db = st.db();
    let mut m = serde_json::Map::new();
    for k in UI_KEYS {
        if let Some(v) = db::get_setting(&db, k) {
            m.insert((*k).into(), Value::String(v));
        }
    }
    Ok(Json(Value::Object(m)))
}

async fn put_settings(_a: AdminUser, State(st): State<AppState>, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    let db = st.db();
    if let Value::Object(m) = v {
        for (k, val) in m {
            if UI_KEYS.contains(&k.as_str()) {
                let s = match val {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                db::set_setting(&db, &k, &s)?;
            }
        }
    }
    Ok(Json(json!({ "ok": true })))
}

/// Réapplique toute la configuration système depuis la base (au démarrage).
pub async fn apply_all_config(st: &AppState) {
    if let Err(e) = crate::storage::apply_mounts(st).await {
        tracing::warn!("montages : {e:#}");
    }
    if let Err(e) = crate::shares::apply(st).await {
        tracing::warn!("partages : {e:#}");
    }
    if let Err(e) = crate::cloud::automount(st).await {
        tracing::warn!("cloud : {e:#}");
    }
    crate::remote::mount_all(st).await;
    crate::storage::apply_tuning(st).await;
    crate::power::apply(st).await;
    if let Err(e) = crate::firewall::apply(st).await {
        tracing::error!("pare-feu : {e:#}");
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/info", get(info))
        .route("/system/stats", get(stats))
        .route("/system/memory", get(memory))
        .route("/system/power", post(power))
        .route("/system/hostname", put(put_hostname))
        .route("/system/timezone", put(put_timezone))
        .route("/system/timezones", get(timezones))
        .route("/system/logs", get(logs))
        .route("/system/services", get(services).post(service_action))
        .route("/system/settings", get(get_settings).put(put_settings))
}

async fn memory(_u: crate::auth::AuthUser) -> axum::Json<serde_json::Value> {
    let (total, avail) = crate::vm::host_memory_mb();
    axum::Json(serde_json::json!({ "total_mb": total, "available_mb": avail }))
}
