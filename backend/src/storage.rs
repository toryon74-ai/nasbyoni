//! Stockage : disques, SMART, volumes (RAID mdadm, fusion mergerfs, disque simple),
//! conseiller RAID, et **migration de niveau RAID sans perte** (1→5, 5→6, 6→5, 0→5, extension…).
//! Nombre de disques illimité.

use crate::{
    auth::{AdminUser, AuthUser},
    cmd::{self, safe_dev, safe_name},
    db::now,
    error::{ApiError, ApiResult},
    jobs::Jobs,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// ---------------------------------------------------------------- disques

#[derive(Serialize, Clone)]
pub struct Disk {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub model: String,
    pub serial: String,
    pub rotational: bool,
    pub transport: String,
    pub removable: bool,
    pub system: bool,
    pub pool: Option<String>,
    pub fstype: String,
    pub partitions: Vec<Value>,
    pub kind: String, // hdd | ssd | nvme | usb
}

pub async fn system_disk() -> Option<String> {
    // disque qui porte la racine (ou le média live)
    let src = cmd::run("findmnt", &["-no", "SOURCE", "/"]).await.ok()?;
    let src = src.trim();
    let src = if src.starts_with("/dev/") { src.to_string() } else {
        cmd::run("findmnt", &["-no", "SOURCE", "/DATA"]).await.ok()?.trim().to_string()
    };
    let pk = cmd::run("lsblk", &["-no", "PKNAME", &src]).await.ok()?;
    let pk = pk.lines().next()?.trim().to_string();
    if pk.is_empty() { None } else { Some(pk) }
}

fn pools_devices(st: &AppState) -> Vec<(String, Vec<String>)> {
    let db = st.db();
    let mut s = match db.prepare("SELECT name, devices FROM pools") { Ok(s) => s, Err(_) => return vec![] };
    s.query_map([], |r| {
        let n: String = r.get(0)?;
        let d: String = r.get(1)?;
        Ok((n, serde_json::from_str::<Vec<String>>(&d).unwrap_or_default()))
    })
    .map(|it| it.filter_map(|x| x.ok()).collect())
    .unwrap_or_default()
}

pub async fn list_disks(st: &AppState) -> anyhow::Result<Vec<Disk>> {
    let out = cmd::run(
        "lsblk",
        &["-J", "-b", "-o", "NAME,PATH,SIZE,TYPE,MODEL,SERIAL,ROTA,TRAN,FSTYPE,MOUNTPOINT,LABEL,RM,HOTPLUG"],
    )
    .await?;
    let v: Value = serde_json::from_str(&out)?;
    let sys = system_disk().await;
    let pools = pools_devices(st);
    let mut disks = vec![];
    for d in v["blockdevices"].as_array().cloned().unwrap_or_default() {
        if d["type"].as_str() != Some("disk") {
            continue;
        }
        let name = d["name"].as_str().unwrap_or("").to_string();
        if name.starts_with("loop") || name.starts_with("zram") || name.starts_with("sr") || name.starts_with("ram") || name.starts_with("fd") {
            continue;
        }
        let path = d["path"].as_str().unwrap_or("").to_string();
        let size = d["size"].as_u64().unwrap_or(0);
        if size == 0 {
            continue;
        }
        let tran = d["tran"].as_str().unwrap_or("").to_string();
        let rota = d["rota"].as_bool().unwrap_or(false);
        let kind = if name.starts_with("nvme") { "nvme" } else if tran == "usb" { "usb" } else if rota { "hdd" } else { "ssd" };
        let parts: Vec<Value> = d["children"].as_array().cloned().unwrap_or_default();
        let pool = pools.iter().find(|(_, devs)| devs.iter().any(|x| x == &path)).map(|(n, _)| n.clone());
        disks.push(Disk {
            system: sys.as_deref() == Some(name.as_str()),
            name,
            path,
            size,
            model: d["model"].as_str().unwrap_or("Disque").trim().to_string(),
            serial: d["serial"].as_str().unwrap_or("").to_string(),
            rotational: rota,
            transport: tran,
            removable: d["rm"].as_bool().unwrap_or(false) || d["hotplug"].as_bool().unwrap_or(false),
            pool,
            fstype: d["fstype"].as_str().unwrap_or("").to_string(),
            partitions: parts,
            kind: kind.into(),
        });
    }
    Ok(disks)
}

async fn get_disks(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Disk>>> {
    Ok(Json(list_disks(&st).await?))
}

#[derive(Deserialize)]
struct WakeQ {
    #[serde(default)]
    wake: bool,
}

async fn smart(_a: AdminUser, Path(name): Path<String>, axum::extract::Query(q): axum::extract::Query<WakeQ>) -> ApiResult<Json<Value>> {
    let dev = safe_dev(&format!("/dev/{name}"))?;
    // sans ?wake=1 on ne réveille pas un disque en veille (la liste des disques est rafraîchie souvent)
    let args: Vec<&str> = if q.wake { vec!["-j", "-a", &dev] } else { vec!["-j", "-n", "standby", "-a", &dev] };
    let (_, out, _) = cmd::try_run("smartctl", &args).await;
    let v: Value = serde_json::from_str(&out).unwrap_or(json!({}));
    if !q.wake && (v["smartctl"]["exit_status"].as_i64() == Some(2) || v["power_mode"].as_str().map(|m| m.contains("STANDBY")).unwrap_or(false)) && v["smart_status"].is_null() {
        return Ok(Json(json!({ "asleep": true, "attributes": [] })));
    }
    let attrs: Vec<Value> = v["ata_smart_attributes"]["table"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|a| json!({ "id": a["id"], "name": a["name"], "value": a["value"], "worst": a["worst"], "thresh": a["thresh"], "raw": a["raw"]["string"] }))
        .collect();
    Ok(Json(json!({
        "passed": v["smart_status"]["passed"],
        "temperature": v["temperature"]["current"],
        "power_on_hours": v["power_on_time"]["hours"],
        "power_cycles": v["power_cycle_count"],
        "model": v["model_name"],
        "firmware": v["firmware_version"],
        "nvme": v["nvme_smart_health_information_log"],
        "attributes": attrs,
        "self_test": {
            "running": v["ata_smart_data"]["self_test"]["status"]["remaining_percent"].is_number()
                || v["nvme_self_test_log"]["current_self_test_operation"]["value"].as_i64().map(|x| x > 0).unwrap_or(false),
            "remaining_percent": v["ata_smart_data"]["self_test"]["status"]["remaining_percent"],
            "status": v["ata_smart_data"]["self_test"]["status"]["string"],
            "short_minutes": v["ata_smart_data"]["self_test"]["polling_minutes"]["short"],
            "long_minutes": v["ata_smart_data"]["self_test"]["polling_minutes"]["extended"],
            "log": v["ata_smart_self_test_log"]["standard"]["table"].as_array().map(|t| t.iter().take(8).map(|e| json!({
                "type": e["type"]["string"], "status": e["status"]["string"], "passed": e["status"]["passed"], "hours": e["lifetime_hours"],
            })).collect::<Vec<_>>()).unwrap_or_else(|| v["nvme_self_test_log"]["table"].as_array().map(|t| t.iter().take(8).map(|e| json!({
                "type": e["self_test_code"]["string"], "status": e["self_test_result"]["string"], "passed": e["self_test_result"]["value"].as_i64() == Some(0), "hours": e["power_on_hours"],
            })).collect()).unwrap_or_default()),
        },
        "reallocated": v["ata_smart_attributes"]["table"].as_array().and_then(|t| t.iter().find(|a| a["id"] == 5)).map(|a| a["raw"]["value"].clone()),
        "pending": v["ata_smart_attributes"]["table"].as_array().and_then(|t| t.iter().find(|a| a["id"] == 197)).map(|a| a["raw"]["value"].clone()),
    })))
}

#[derive(Deserialize)]
struct SmartTest {
    kind: String,
}

async fn smart_test(_a: AdminUser, Path(name): Path<String>, Json(t): Json<SmartTest>) -> ApiResult<Json<Value>> {
    let dev = safe_dev(&format!("/dev/{name}"))?;
    if t.kind == "abort" {
        cmd::run("smartctl", &["-X", &dev]).await?;
        return Ok(Json(json!({ "ok": true })));
    }
    let k = if t.kind == "long" { "long" } else { "short" };
    // NVMe et SATA : smartctl choisit la bonne commande d'autotest
    cmd::run("smartctl", &["-t", k, &dev]).await?;
    crate::hardware::invalidate_health(&name);
    Ok(Json(json!({ "ok": true })))
}

fn part_path(dev: &str, n: u32) -> String {
    if dev.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        format!("{dev}p{n}")
    } else {
        format!("{dev}{n}")
    }
}

async fn ensure_free(st: &AppState, devs: &[String]) -> ApiResult<()> {
    let disks = list_disks(st).await?;
    for d in devs {
        safe_dev(d)?;
        let Some(disk) = disks.iter().find(|x| &x.path == d) else {
            return Err(ApiError::bad(format!("disque introuvable : {d}")));
        };
        if disk.system {
            return Err(ApiError::bad(format!("{d} est le disque système, impossible de l'utiliser")));
        }
        if let Some(p) = &disk.pool {
            return Err(ApiError::bad(format!("{d} fait déjà partie du volume « {p} »")));
        }
    }
    Ok(())
}

/// Efface un disque et crée une partition unique. Renvoie le chemin de la partition.
async fn prepare_disk(dev: &str, raid: bool) -> anyhow::Result<String> {
    let _ = cmd::run("wipefs", &["-a", dev]).await;
    let _ = cmd::run("sgdisk", &["--zap-all", dev]).await;
    let code = if raid { "1:FD00" } else { "1:8300" };
    cmd::run("sgdisk", &["-n", "1:0:0", "-t", code, dev]).await?;
    let _ = cmd::run("partprobe", &[dev]).await;
    let _ = cmd::run("udevadm", &["settle"]).await;
    let p = part_path(dev, 1);
    let _ = cmd::run("wipefs", &["-a", &p]).await;
    Ok(p)
}

async fn mkfs(fs: &str, dev: &str, label: &str) -> anyhow::Result<()> {
    let label: String = label.chars().take(12).collect();
    match fs {
        "btrfs" => cmd::run("mkfs.btrfs", &["-f", "-L", &label, dev]).await?,
        "xfs" => cmd::run("mkfs.xfs", &["-f", "-L", &label, dev]).await?,
        // quotas utilisateur et par dossier (projet) intégrés dès la création
        _ => cmd::run("mkfs.ext4", &["-F", "-m", "0", "-L", &label, "-O", "quota,project", "-E", "lazy_itable_init=1,lazy_journal_init=1", dev]).await?,
    };
    Ok(())
}

/// Met le périphérique sous LVM (VG nb_<nom>, LV « data ») pour pouvoir y ajouter un cache SSD.
async fn lvm_wrap(dev: &str, name: &str) -> anyhow::Result<String> {
    let vg = format!("nb_{name}");
    cmd::run("pvcreate", &["-ff", "-y", dev]).await?;
    cmd::run("vgcreate", &["-y", &vg, dev]).await?;
    cmd::run("lvcreate", &["-y", "--wipesignatures", "y", "-l", "100%FREE", "-n", "data", &vg, dev]).await?;
    Ok(format!("/dev/{vg}/data"))
}

/// Agrandit le volume après ajout de disques (RAID → LVM → système de fichiers).
async fn grow_pool(p: &Pool) -> anyhow::Result<()> {
    let dev = data_dev(p).ok_or_else(|| anyhow::anyhow!("volume sans périphérique"))?;
    if p.lvm {
        let vg = vg_name(p);
        let base = base_dev(p).unwrap_or_default();
        // le cache est détaché le temps de l'agrandissement, puis réattaché
        let had_cache = p.cache.is_some();
        if had_cache {
            cmd::run("lvconvert", &["-y", "--splitcache", &format!("{vg}/data")]).await?;
        }
        cmd::run("pvresize", &[&base]).await?;
        let _ = cmd::run("lvextend", &["-l", "+100%FREE", &format!("{vg}/data"), &base]).await;
        if had_cache {
            let mode = p.cache.as_ref().and_then(|c| c["mode"].as_str()).unwrap_or("writethrough").to_string();
            cmd::run("lvconvert", &["-y", "--type", "cache", "--cachevol", "cache", "--cachemode", &mode, &format!("{vg}/data")]).await?;
        }
    }
    grow_fs(&p.fs, &dev, &p.mountpoint).await
}

async fn grow_fs(fs: &str, dev: &str, mountpoint: &str) -> anyhow::Result<()> {
    match fs {
        "btrfs" => cmd::run("btrfs", &["filesystem", "resize", "max", mountpoint]).await?,
        "xfs" => cmd::run("xfs_growfs", &[mountpoint]).await?,
        _ => cmd::run("resize2fs", &[dev]).await?,
    };
    Ok(())
}

async fn uuid_of(dev: &str) -> anyhow::Result<String> {
    Ok(cmd::run("blkid", &["-s", "UUID", "-o", "value", dev]).await?.trim().to_string())
}

// ---------------------------------------------------------------- volumes (pools)

#[derive(Serialize, Clone)]
pub struct Pool {
    pub name: String,
    pub kind: String,
    pub level: Option<String>,
    pub fs: String,
    pub devices: Vec<String>,
    pub md_dev: Option<String>,
    pub mountpoint: String,
    pub created_at: i64,
    /// volume géré par LVM (nécessaire pour le cache SSD)
    #[serde(default)]
    pub lvm: bool,
    /// cache SSD attaché : { devices, mode, md }
    #[serde(default)]
    pub cache: Option<Value>,
    /// quotas activés (ext4 / XFS)
    #[serde(default)]
    pub quota: bool,
}

pub fn vg_name(p: &Pool) -> String {
    format!("nb_{}", p.name)
}

/// Périphérique qui porte le système de fichiers du volume
pub fn data_dev(p: &Pool) -> Option<String> {
    if p.lvm {
        return Some(format!("/dev/{}/data", vg_name(p)));
    }
    match p.kind.as_str() {
        "raid" => p.md_dev.clone(),
        "single" => p.devices.first().map(|d| part_path(d, 1)),
        _ => None,
    }
}

/// Support physique (PV) du volume LVM : le RAID ou la partition unique
fn base_dev(p: &Pool) -> Option<String> {
    match p.kind.as_str() {
        "raid" => p.md_dev.clone(),
        "single" => p.devices.first().map(|d| part_path(d, 1)),
        _ => None,
    }
}

pub fn load_pools(st: &AppState) -> Vec<Pool> {
    let db = st.db();
    let mut s = match db.prepare("SELECT name,kind,level,fs,devices,md_dev,mountpoint,created_at,lvm,cache,quota FROM pools ORDER BY name") {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    s.query_map([], |r| {
        Ok(Pool {
            name: r.get(0)?,
            kind: r.get(1)?,
            level: r.get(2)?,
            fs: r.get(3)?,
            devices: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
            md_dev: r.get(5)?,
            mountpoint: r.get(6)?,
            created_at: r.get(7)?,
            lvm: r.get::<_, i64>(8)? == 1,
            cache: r.get::<_, Option<String>>(9)?.and_then(|c| serde_json::from_str(&c).ok()),
            quota: r.get::<_, i64>(10)? == 1,
        })
    })
    .map(|it| it.filter_map(|x| x.ok()).collect())
    .unwrap_or_default()
}

fn load_pool(st: &AppState, name: &str) -> ApiResult<Pool> {
    load_pools(st).into_iter().find(|p| p.name == name).ok_or_else(|| ApiError::not_found("volume introuvable"))
}

fn save_pool(st: &AppState, p: &Pool) -> ApiResult<()> {
    st.db().execute(
        "INSERT INTO pools(name,kind,level,fs,devices,md_dev,mountpoint,created_at,lvm,cache,quota) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
         ON CONFLICT(name) DO UPDATE SET kind=excluded.kind, level=excluded.level, fs=excluded.fs,
         devices=excluded.devices, md_dev=excluded.md_dev, mountpoint=excluded.mountpoint,
         lvm=excluded.lvm, cache=excluded.cache, quota=excluded.quota",
        params![p.name, p.kind, p.level, p.fs, serde_json::to_string(&p.devices)?, p.md_dev, p.mountpoint, p.created_at,
                p.lvm as i64, p.cache.as_ref().map(|c| c.to_string()), p.quota as i64],
    )?;
    Ok(())
}

#[derive(Serialize, Default)]
struct RaidDetail {
    state: String,
    active: u32,
    working: u32,
    failed: u32,
    spare: u32,
    sync_action: String,
    sync_percent: Option<f32>,
    sync_speed: String,
    sync_eta: String,
    members: Vec<Value>,
}

fn md_name(md_dev: &str) -> String {
    // /dev/md/tank -> md127 (via le lien symbolique)
    std::fs::canonicalize(md_dev)
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()))
        .unwrap_or_else(|| md_dev.trim_start_matches("/dev/").to_string())
}

fn mdstat_progress(md: &str) -> (Option<f32>, String, String) {
    let txt = std::fs::read_to_string("/proc/mdstat").unwrap_or_default();
    let mut found = false;
    for l in txt.lines() {
        if l.starts_with(md) {
            found = true;
            continue;
        }
        if found {
            if l.trim().is_empty() || (!l.starts_with(' ') && !l.starts_with('\t')) {
                break;
            }
            if let Some(i) = l.find('%') {
                let start = l[..i].rfind(|c: char| c == '=' || c == ' ').map(|x| x + 1).unwrap_or(0);
                let pct = l[start..i].trim().parse::<f32>().ok();
                let finish = l.split("finish=").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("").to_string();
                let speed = l.split("speed=").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("").to_string();
                return (pct, speed, finish);
            }
        }
    }
    (None, String::new(), String::new())
}

async fn raid_detail(md_dev: &str) -> RaidDetail {
    let mut d = RaidDetail::default();
    let out = cmd::run("mdadm", &["--detail", md_dev]).await.unwrap_or_default();
    for l in out.lines() {
        let l = l.trim();
        let kv = |k: &str| l.strip_prefix(k).map(|r| r.trim_start_matches([' ', ':']).trim().to_string());
        if let Some(v) = kv("State :") { d.state = v; }
        if let Some(v) = kv("Active Devices :") { d.active = v.parse().unwrap_or(0); }
        if let Some(v) = kv("Working Devices :") { d.working = v.parse().unwrap_or(0); }
        if let Some(v) = kv("Failed Devices :") { d.failed = v.parse().unwrap_or(0); }
        if let Some(v) = kv("Spare Devices :") { d.spare = v.parse().unwrap_or(0); }
        // lignes des membres :  Number Major Minor RaidDevice State
        let cols: Vec<&str> = l.split_whitespace().collect();
        if cols.len() >= 5 && cols[0].parse::<i32>().is_ok() && cols.last().map(|c| c.starts_with("/dev/")).unwrap_or(false) {
            let dev = cols.last().unwrap().to_string();
            let state = cols[4..cols.len() - 1].join(" ");
            d.members.push(json!({ "device": dev, "state": state }));
        }
    }
    let md = md_name(md_dev);
    d.sync_action = std::fs::read_to_string(format!("/sys/block/{md}/md/sync_action")).unwrap_or_default().trim().to_string();
    let (p, s, e) = mdstat_progress(&md);
    d.sync_percent = p;
    d.sync_speed = s;
    d.sync_eta = e;
    d
}

async fn df(mountpoint: &str) -> (u64, u64) {
    let out = cmd::run("df", &["-B1", "--output=size,used", mountpoint]).await.unwrap_or_default();
    let l = out.lines().nth(1).unwrap_or("");
    let v: Vec<u64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0))
}

async fn get_pools(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    let mut out = vec![];
    let disk_sizes: Vec<(String, u64)> = list_disks(&st).await.unwrap_or_default().into_iter().map(|d| (d.path, d.size)).collect();
    for p in load_pools(&st) {
        let (size, used) = df(&p.mountpoint).await;
        let mounted = cmd::try_run("mountpoint", &["-q", &p.mountpoint]).await.0 == 0;
        let detail = match &p.md_dev {
            Some(md) => serde_json::to_value(raid_detail(md).await)?,
            None => Value::Null,
        };
        let mut v = serde_json::to_value(&p)?;
        v["size"] = json!(size);
        v["used"] = json!(used);
        v["mounted"] = json!(mounted);
        v["raid"] = detail;
        v["migrations"] = json!(possible_migrations(&p));
        let sizes: Vec<u64> = p.devices.iter().filter_map(|d| disk_sizes.iter().find(|x| &x.0 == d).map(|x| x.1)).collect();
        v["raw"] = json!(sizes.iter().sum::<u64>());
        v["usable_theory"] = json!(usable_for(&p.kind, p.level.as_deref(), &sizes));
        v["tolerance"] = json!(tolerance_for(&p.kind, p.level.as_deref(), sizes.len()));
        if p.lvm && p.cache.is_some() {
            v["cache_stats"] = cache_stats(&p).await;
        }
        out.push(v);
    }
    // la partition système /DATA apparaît aussi
    let (size, used) = df(&st.cfg.data_root).await;
    out.insert(0, json!({ "name": "Système (DATA)", "kind": "system", "mountpoint": st.cfg.data_root, "size": size, "used": used, "mounted": true, "devices": [], "fs": "ext4" }));
    Ok(Json(out))
}

#[derive(Deserialize)]
struct CreatePool {
    name: String,
    kind: String,           // raid | merge | single
    level: Option<String>,  // 0 1 5 6 10
    devices: Vec<String>,
    fs: Option<String>,
}

fn min_disks(level: &str) -> usize {
    match level { "0" | "1" => 2, "5" => 3, "6" | "10" => 4, _ => 1 }
}

async fn create_pool(_a: AdminUser, State(st): State<AppState>, Json(c): Json<CreatePool>) -> ApiResult<Json<Value>> {
    let name = safe_name(&c.name)?;
    if load_pools(&st).iter().any(|p| p.name == name) {
        return Err(ApiError::bad("un volume porte déjà ce nom"));
    }
    if c.devices.is_empty() {
        return Err(ApiError::bad("choisissez au moins un disque"));
    }
    ensure_free(&st, &c.devices).await?;
    let fs = c.fs.clone().unwrap_or_else(|| "ext4".into());
    if !["ext4", "btrfs", "xfs"].contains(&fs.as_str()) {
        return Err(ApiError::bad("système de fichiers inconnu"));
    }
    match c.kind.as_str() {
        "raid" => {
            let lvl = c.level.clone().ok_or_else(|| ApiError::bad("niveau RAID manquant"))?;
            if !["0", "1", "5", "6", "10"].contains(&lvl.as_str()) {
                return Err(ApiError::bad("niveau RAID inconnu"));
            }
            if c.devices.len() < min_disks(&lvl) {
                return Err(ApiError::bad(format!("le RAID {lvl} demande au moins {} disques", min_disks(&lvl))));
            }
            if lvl == "10" && c.devices.len() % 2 != 0 {
                return Err(ApiError::bad("le RAID 10 demande un nombre pair de disques"));
            }
        }
        "single" if c.devices.len() != 1 => return Err(ApiError::bad("un disque simple = un seul disque")),
        "single" | "merge" => {}
        _ => return Err(ApiError::bad("type de volume inconnu")),
    }

    let st2 = st.clone();
    let title = format!("Création du volume « {name} »");
    let job = st.jobs.spawn("storage", &title, move |jobs, jid| async move {
        let mountpoint = format!("{}/{}", st2.cfg.pools_root, name);
        std::fs::create_dir_all(&mountpoint)?;
        let mut pool = Pool {
            name: name.clone(), kind: c.kind.clone(), level: c.level.clone(), fs: fs.clone(),
            devices: c.devices.clone(), md_dev: None, mountpoint: mountpoint.clone(), created_at: now(),
            lvm: false, cache: None, quota: false,
        };
        match c.kind.as_str() {
            "raid" => {
                jobs.progress(&jid, 5.0, "préparation des disques");
                let mut parts = vec![];
                for d in &c.devices { parts.push(prepare_disk(d, true).await?); }
                let md = format!("/dev/md/{name}");
                let lvl = c.level.clone().unwrap();
                let n = parts.len().to_string();
                let mut args: Vec<String> = vec![
                    "--create".into(), md.clone(), "--run".into(), format!("--level={lvl}"),
                    format!("--raid-devices={n}"), "--metadata=1.2".into(), format!("--name={name}"),
                    "--homehost=any".into(), "--bitmap=internal".into(),
                ];
                if lvl == "0" { args.retain(|a| a != "--bitmap=internal"); }
                args.extend(parts.clone());
                jobs.progress(&jid, 25.0, "création du RAID");
                cmd::run_owned("mdadm", &args).await?;
                jobs.progress(&jid, 45.0, "LVM (pour le cache SSD)");
                let lv = lvm_wrap(&md, &name).await?;
                jobs.progress(&jid, 55.0, "formatage");
                mkfs(&fs, &lv, &name).await?;
                pool.md_dev = Some(md);
                pool.lvm = true;
                pool.quota = fs == "ext4" || fs == "xfs";
                save_mdadm_conf().await;
            }
            "single" => {
                jobs.progress(&jid, 20.0, "préparation du disque");
                let p = prepare_disk(&c.devices[0], false).await?;
                let lv = lvm_wrap(&p, &name).await?;
                jobs.progress(&jid, 50.0, "formatage");
                mkfs(&fs, &lv, &name).await?;
                pool.lvm = true;
                pool.quota = fs == "ext4" || fs == "xfs";
            }
            _ => {
                // merge : chaque disque formaté séparément puis fusionnés par mergerfs
                for (i, d) in c.devices.iter().enumerate() {
                    jobs.progress(&jid, 10.0 + 70.0 * i as f32 / c.devices.len() as f32, &format!("formatage de {d}"));
                    let p = prepare_disk(d, false).await?;
                    mkfs(&fs, &p, &format!("{}{}", &name.chars().take(9).collect::<String>(), i)).await?;
                }
            }
        }
        save_pool(&st2, &pool).map_err(|e| anyhow::anyhow!(e.message))?;
        jobs.progress(&jid, 90.0, "montage");
        apply_mounts(&st2).await?;
        Ok(format!("Volume « {name} » prêt dans {mountpoint}"))
    });
    Ok(Json(json!({ "job": job })))
}

async fn save_mdadm_conf() {
    if let Ok(scan) = cmd::run("mdadm", &["--detail", "--scan"]).await {
        let conf = format!(
            "# Généré par nasbyoni\nHOMEHOST <ignore>\nMAILADDR root\nDEVICE partitions\n{scan}"
        );
        let _ = std::fs::create_dir_all("/etc/mdadm");
        let _ = std::fs::write("/etc/mdadm/mdadm.conf", conf);
        // initramfs mis à jour en arrière-plan (assemblage au démarrage)
        tokio::spawn(async { let _ = cmd::run("update-initramfs", &["-u"]).await; });
    }
}

/// Écrit le bloc nasbyoni de /etc/fstab et monte tout.
pub async fn apply_mounts(st: &AppState) -> anyhow::Result<()> {
    if st.cfg.dev_mode {
        return Ok(());
    }
    let _ = cmd::run("mdadm", &["--assemble", "--scan"]).await;
    let _ = cmd::run("vgchange", &["-ay"]).await;
    let mut lines = vec![];
    for p in load_pools(st) {
        let qopts = match (p.quota, p.fs.as_str()) {
            (true, "ext4") => ",usrquota,prjquota",
            (true, "xfs") => ",uquota,pquota",
            _ => "",
        };
        let opts = format!("defaults,nofail,x-systemd.device-timeout=15s{qopts}");
        match p.kind.as_str() {
            "raid" | "single" => {
                if let Some(dev) = data_dev(&p) {
                    if let Ok(u) = uuid_of(&dev).await {
                        if !u.is_empty() { lines.push(format!("UUID={u} {} {} {opts} 0 2", p.mountpoint, p.fs)); }
                    }
                }
            }
            "merge" => {
                let mut branches = vec![];
                for (i, d) in p.devices.iter().enumerate() {
                    let b = format!("{}/.disks/{}-{}", st.cfg.pools_root, p.name, i);
                    std::fs::create_dir_all(&b)?;
                    if let Ok(u) = uuid_of(&part_path(d, 1)).await {
                        if !u.is_empty() {
                            lines.push(format!("UUID={u} {b} {} {opts} 0 2", p.fs));
                            branches.push(b);
                        }
                    }
                }
                if !branches.is_empty() {
                    lines.push(format!(
                        "{} {} fuse.mergerfs defaults,nofail,allow_other,use_ino,cache.files=partial,dropcacheonclose=true,category.create=mfs,minfreespace=4G,fsname={} 0 0",
                        branches.join(":"), p.mountpoint, p.name
                    ));
                }
            }
            _ => {}
        }
        std::fs::create_dir_all(&p.mountpoint)?;
    }
    let fstab = std::fs::read_to_string("/etc/fstab").unwrap_or_default();
    let mut kept = vec![];
    let mut skip = false;
    for l in fstab.lines() {
        if l.contains("# nasbyoni-pools-begin") { skip = true; continue; }
        if l.contains("# nasbyoni-pools-end") { skip = false; continue; }
        if !skip { kept.push(l.to_string()); }
    }
    kept.push("# nasbyoni-pools-begin (géré par l'interface web, ne pas modifier)".into());
    kept.extend(lines);
    kept.push("# nasbyoni-pools-end".into());
    std::fs::write("/etc/fstab", kept.join("\n") + "\n")?;
    let _ = cmd::run("systemctl", &["daemon-reload"]).await;
    let _ = cmd::run("mount", &["-a"]).await;
    Ok(())
}

#[derive(Deserialize)]
struct DeletePool {
    wipe: Option<bool>,
}

async fn delete_pool(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(d): Json<DeletePool>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    let _ = cmd::run("umount", &["-l", &p.mountpoint]).await;
    if p.kind == "merge" {
        for i in 0..p.devices.len() {
            let _ = cmd::run("umount", &["-l", &format!("{}/.disks/{}-{}", st.cfg.pools_root, p.name, i)]).await;
        }
    }
    if p.lvm {
        if p.cache.is_some() {
            let _ = remove_cache_inner(&p).await;
        }
        let _ = cmd::run("vgremove", &["-ff", "-y", &vg_name(&p)]).await;
        if let Some(b) = base_dev(&p) {
            let _ = cmd::run("pvremove", &["-ff", "-y", &b]).await;
        }
    }
    if let Some(md) = &p.md_dev {
        cmd::run("mdadm", &["--stop", md]).await?;
        for d in &p.devices {
            let _ = cmd::run("mdadm", &["--zero-superblock", &part_path(d, 1)]).await;
        }
    }
    if d.wipe.unwrap_or(true) {
        for dev in &p.devices {
            let _ = cmd::run("wipefs", &["-a", dev]).await;
            let _ = cmd::run("sgdisk", &["--zap-all", dev]).await;
        }
    }
    st.db().execute("DELETE FROM pools WHERE name=?1", [&name])?;
    save_mdadm_conf().await;
    apply_mounts(&st).await?;
    let _ = std::fs::remove_dir(&p.mountpoint);
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- conseiller RAID

#[derive(Deserialize)]
struct AdvisorReq {
    devices: Vec<String>,
}

#[derive(Serialize)]
pub struct RaidOption {
    kind: String,
    level: Option<String>,
    label: String,
    usable: u64,
    wasted: u64,
    tolerance: String,
    speed: String,
    recommended: bool,
    note: String,
    possible: bool,
}

pub fn advise(sizes: &[u64]) -> Vec<RaidOption> {
    let n = sizes.len();
    let min = sizes.iter().copied().min().unwrap_or(0);
    let max = sizes.iter().copied().max().unwrap_or(0);
    let total: u64 = sizes.iter().sum();
    let mixed = min > 0 && (max as f64 / min as f64) > 1.25;
    let rec: &str = if n <= 1 { "single" } else if mixed && n >= 2 { "merge" } else if n == 2 { "1" } else if n <= 4 { "5" } else { "6" };
    let mk = |kind: &str, level: Option<&str>, label: &str, min_n: usize, usable: u64, tol: &str, speed: &str, note: &str| {
        let key = level.unwrap_or(kind);
        let possible = n >= min_n && !(level == Some("10") && n % 2 != 0);
        RaidOption {
            kind: kind.into(), level: level.map(String::from), label: label.into(),
            usable: if possible { usable } else { 0 },
            wasted: if possible && kind == "raid" { total.saturating_sub(min * n as u64) } else { 0 },
            tolerance: tol.into(), speed: speed.into(), recommended: possible && key == rec,
            note: note.into(), possible,
        }
    };
    vec![
        mk("raid", Some("1"), "RAID 1 — miroir", 2, min, &format!("{} disque(s)", n.saturating_sub(1)), "lecture rapide",
           "Chaque disque est une copie complète. Très sûr, mais on n'utilise que la place d'un disque. Migrable vers RAID 5 en ajoutant des disques."),
        mk("raid", Some("5"), "RAID 5 — parité simple", 3, min * (n.saturating_sub(1)) as u64, "1 disque", "rapide",
           "Bon équilibre place / sécurité. Un disque peut tomber en panne. Migrable vers RAID 6 en ajoutant un disque."),
        mk("raid", Some("6"), "RAID 6 — double parité", 4, min * (n.saturating_sub(2)) as u64, "2 disques", "correct",
           "Deux disques peuvent tomber en panne en même temps. Conseillé à partir de 5 disques ou avec de gros disques."),
        mk("raid", Some("10"), "RAID 10 — miroir + bande", 4, min * (n / 2) as u64, "1 par paire", "très rapide",
           "Rapide et sûr (idéal pour les VM), mais la moitié de la place est utilisée par les copies."),
        mk("raid", Some("0"), "RAID 0 — bande (aucune protection)", 2, min * n as u64, "aucune", "le plus rapide",
           "Toute la place, vitesse maximale, mais si un disque meurt TOUT est perdu. Migrable vers RAID 5."),
        mk("merge", None, "Fusion (mergerfs) — un seul grand dossier", 2, total, "aucune (seul le disque mort est perdu)", "celle d'un disque",
           "Additionne des disques de tailles différentes sans rien perdre en place. Ajout d'un disque à tout moment. À combiner avec des sauvegardes."),
        mk("single", None, "Disques séparés", 1, total, "aucune", "celle d'un disque",
           "Chaque disque devient un volume indépendant (comme des clés USB)."),
    ]
}

pub fn usable_for(kind: &str, level: Option<&str>, sizes: &[u64]) -> u64 {
    let n = sizes.len() as u64;
    let min = sizes.iter().copied().min().unwrap_or(0);
    match (kind, level) {
        ("raid", Some("0")) => min * n,
        ("raid", Some("1")) => min,
        ("raid", Some("5")) => min * n.saturating_sub(1),
        ("raid", Some("6")) => min * n.saturating_sub(2),
        ("raid", Some("10")) => min * (n / 2),
        _ => sizes.iter().sum(),
    }
}

pub fn tolerance_for(kind: &str, level: Option<&str>, n: usize) -> usize {
    match (kind, level) {
        ("raid", Some("1")) => n.saturating_sub(1),
        ("raid", Some("5")) | ("raid", Some("10")) => 1,
        ("raid", Some("6")) => 2,
        _ => 0,
    }
}

async fn advisor(_a: AdminUser, State(st): State<AppState>, Json(r): Json<AdvisorReq>) -> ApiResult<Json<Value>> {
    let disks = list_disks(&st).await?;
    let sizes: Vec<u64> = r.devices.iter().filter_map(|d| disks.iter().find(|x| &x.path == d).map(|x| x.size)).collect();
    Ok(Json(json!({ "count": sizes.len(), "raw": sizes.iter().sum::<u64>(), "options": advise(&sizes) })))
}

// ---------------------------------------------------------------- migration de niveau RAID

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "op")]
enum Step {
    /// Convertir RAID1 (2 disques) en RAID5 (2 disques)
    Level1To5,
    /// Convertir RAID0 (n) en RAID5 (n+1) avec un disque ajouté
    Level0To5 { disk: String },
    /// Convertir RAID5 (n) en RAID6 (n+1) avec un disque ajouté
    Level5To6 { disk: String, devices: usize },
    /// Convertir RAID6 (n) en RAID5 (n-1) : un disque est libéré
    Level6To5 { devices: usize },
    /// Ajouter des disques et agrandir (même niveau)
    Grow { disks: Vec<String>, devices: usize },
    /// Ajouter un disque de secours
    AddSpare { disk: String },
}

fn plan(from: &str, n: usize, to: &str, add: &[String]) -> Result<Vec<Step>, String> {
    let mut steps = vec![];
    let mut add: Vec<String> = add.to_vec();
    let mut cur = n;
    let take = |v: &mut Vec<String>| v.remove(0);
    match (from, to) {
        (a, b) if a == b => {
            if add.is_empty() { return Err("ajoutez au moins un disque pour agrandir".into()); }
            if a == "10" && (n + add.len()) % 2 != 0 { return Err("le RAID 10 doit garder un nombre pair de disques".into()); }
            steps.push(Step::Grow { devices: n + add.len(), disks: add });
            return Ok(steps);
        }
        ("1", "5") | ("1", "6") => {
            if n != 2 { return Err("la conversion RAID 1 → 5 se fait depuis un miroir de 2 disques (retirez d'abord les copies en trop)".into()); }
            steps.push(Step::Level1To5);
            if to == "6" {
                if add.len() < 2 { return Err("RAID 1 → RAID 6 demande au moins 2 disques en plus".into()); }
                let d = take(&mut add); cur += 1;
                steps.push(Step::Grow { disks: vec![d], devices: cur });
                let d = take(&mut add); cur += 1;
                steps.push(Step::Level5To6 { disk: d, devices: cur });
            }
        }
        ("0", "5") | ("0", "6") => {
            if add.is_empty() { return Err("RAID 0 → 5 demande un disque en plus (pour la parité)".into()); }
            let d = take(&mut add); cur += 1;
            steps.push(Step::Level0To5 { disk: d });
            if to == "6" {
                if add.is_empty() { return Err("RAID 0 → 6 demande au moins 2 disques en plus".into()); }
                let d = take(&mut add); cur += 1;
                steps.push(Step::Level5To6 { disk: d, devices: cur });
            }
        }
        ("5", "6") => {
            if add.is_empty() { return Err("RAID 5 → 6 demande un disque en plus (2e parité)".into()); }
            let d = take(&mut add); cur += 1;
            steps.push(Step::Level5To6 { disk: d, devices: cur });
        }
        ("6", "5") => {
            if n < 4 { return Err("RAID 6 trop petit".into()); }
            cur -= 1;
            steps.push(Step::Level6To5 { devices: cur });
        }
        _ => return Err(format!(
            "mdadm ne sait pas passer du RAID {from} au RAID {to} sans tout effacer. Sauvegardez les données puis recréez le volume."
        )),
    }
    if !add.is_empty() {
        cur += add.len();
        steps.push(Step::Grow { disks: add, devices: cur });
    }
    Ok(steps)
}

fn possible_migrations(p: &Pool) -> Vec<Value> {
    if p.kind != "raid" { return vec![]; }
    let lvl = p.level.clone().unwrap_or_default();
    let n = p.devices.len();
    let mut v = vec![];
    let push = |v: &mut Vec<Value>, to: &str, need: usize, note: &str| {
        v.push(json!({ "to": to, "min_add": need, "note": note }));
    };
    match lvl.as_str() {
        "0" => { push(&mut v, "5", 1, "ajoute une parité : 1 disque peut tomber"); push(&mut v, "6", 2, "double parité"); push(&mut v, "0", 1, "agrandir"); }
        "1" => { if n == 2 { push(&mut v, "5", 1, "plus de place, toujours 1 disque de tolérance"); push(&mut v, "6", 2, "2 disques de tolérance"); } push(&mut v, "1", 1, "ajouter une copie miroir"); }
        "5" => { push(&mut v, "6", 1, "passer à 2 disques de tolérance"); push(&mut v, "5", 1, "agrandir avec plus de disques"); }
        "6" => { push(&mut v, "5", 0, "récupérer la place d'un disque (moins sûr)"); push(&mut v, "6", 1, "agrandir avec plus de disques"); }
        "10" => { push(&mut v, "10", 2, "agrandir (par paires)"); }
        _ => {}
    }
    v
}

#[derive(Deserialize)]
struct MigrateReq {
    to: String,
    add: Vec<String>,
}

async fn plan_migration(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<MigrateReq>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    let from = p.level.clone().unwrap_or_default();
    let steps = plan(&from, p.devices.len(), &r.to, &r.add).map_err(ApiError::bad)?;
    let disks = list_disks(&st).await?;
    let size_of = |d: &String| disks.iter().find(|x| &x.path == d).map(|x| x.size).unwrap_or(0);
    let before: Vec<u64> = p.devices.iter().map(size_of).collect();
    let mut after = before.clone();
    after.extend(r.add.iter().map(size_of));
    if from == "6" && r.to == "5" && r.add.is_empty() {
        after.pop();
    }
    Ok(Json(json!({
        "steps": steps,
        "before": { "raw": before.iter().sum::<u64>(), "usable": usable_for("raid", Some(&from), &before), "tolerance": tolerance_for("raid", Some(&from), before.len()), "disks": before.len() },
        "after": { "raw": after.iter().sum::<u64>(), "usable": usable_for("raid", Some(&r.to), &after), "tolerance": tolerance_for("raid", Some(&r.to), after.len()), "disks": after.len() },
    })))
}

async fn wait_idle(jobs: &Jobs, jid: &str, md: &str, base: f32, span: f32, label: &str) -> anyhow::Result<()> {
    let name = md_name(md);
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let action = std::fs::read_to_string(format!("/sys/block/{name}/md/sync_action")).unwrap_or_default();
        let (pct, speed, eta) = mdstat_progress(&name);
        let action = action.trim();
        if action == "idle" && pct.is_none() {
            return Ok(());
        }
        let p = pct.unwrap_or(0.0);
        jobs.progress(jid, base + span * p / 100.0, &format!("{label} : {p:.1} % ({speed}, reste {eta})"));
    }
}

async fn migrate(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<MigrateReq>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    let md = p.md_dev.clone().ok_or_else(|| ApiError::bad("ce volume n'est pas un RAID"))?;
    let detail = raid_detail(&md).await;
    if detail.failed > 0 || detail.state.contains("degraded") {
        return Err(ApiError::bad("le RAID est dégradé : remplacez d'abord le disque en panne"));
    }
    if detail.sync_action != "idle" && !detail.sync_action.is_empty() {
        return Err(ApiError::bad("une synchronisation est en cours, attendez la fin"));
    }
    ensure_free(&st, &r.add).await?;
    let from = p.level.clone().unwrap_or_default();
    let steps = plan(&from, p.devices.len(), &r.to, &r.add).map_err(ApiError::bad)?;
    let st2 = st.clone();
    let title = format!("RAID « {name} » : RAID {from} → RAID {}", r.to);
    let to = r.to.clone();
    let job = st.jobs.spawn("raid", &title, move |jobs, jid| async move {
        let backup = format!("{}/md-{}-reshape.bak", st2.cfg.state_dir, p.name);
        let mut pool = p.clone();
        let total = steps.len() as f32;
        for (i, step) in steps.iter().enumerate() {
            let base = 100.0 * i as f32 / (total + 0.2);
            let span = 100.0 / (total + 0.2);
            match step {
                Step::Level1To5 => {
                    jobs.progress(&jid, base, "conversion RAID 1 → RAID 5");
                    cmd::run("mdadm", &["--grow", &md, "--level=5"]).await?;
                    pool.level = Some("5".into());
                }
                Step::Level0To5 { disk } => {
                    jobs.progress(&jid, base, "conversion RAID 0 → RAID 5");
                    let part = prepare_disk(disk, true).await?;
                    cmd::run("mdadm", &["--grow", &md, "--level=5"]).await?;
                    cmd::run("mdadm", &["--manage", &md, "--add", &part]).await?;
                    pool.devices.push(disk.clone());
                    pool.level = Some("5".into());
                }
                Step::Level5To6 { disk, devices } => {
                    jobs.progress(&jid, base, "conversion RAID 5 → RAID 6");
                    let part = prepare_disk(disk, true).await?;
                    cmd::run("mdadm", &["--manage", &md, "--add", &part]).await?;
                    cmd::run_owned("mdadm", &[
                        "--grow".into(), md.clone(), "--level=6".into(),
                        format!("--raid-devices={devices}"), format!("--backup-file={backup}"),
                    ]).await?;
                    pool.devices.push(disk.clone());
                    pool.level = Some("6".into());
                }
                Step::Level6To5 { devices } => {
                    jobs.progress(&jid, base, "conversion RAID 6 → RAID 5");
                    cmd::run_owned("mdadm", &[
                        "--grow".into(), md.clone(), "--level=5".into(),
                        format!("--raid-devices={devices}"), format!("--backup-file={backup}"),
                    ]).await?;
                    pool.level = Some("5".into());
                }
                Step::Grow { disks, devices } => {
                    jobs.progress(&jid, base, "ajout des disques");
                    for d in disks {
                        let part = prepare_disk(d, true).await?;
                        cmd::run("mdadm", &["--manage", &md, "--add", &part]).await?;
                        pool.devices.push(d.clone());
                    }
                    cmd::run_owned("mdadm", &[
                        "--grow".into(), md.clone(), format!("--raid-devices={devices}"),
                        format!("--backup-file={backup}"),
                    ]).await?;
                }
                Step::AddSpare { disk } => {
                    let part = prepare_disk(disk, true).await?;
                    cmd::run("mdadm", &["--manage", &md, "--add-spare", &part]).await?;
                    pool.devices.push(disk.clone());
                }
            }
            save_pool(&st2, &pool).map_err(|e| anyhow::anyhow!(e.message))?;
            wait_idle(&jobs, &jid, &md, base, span, "remodelage").await?;
        }
        // disques libérés (RAID 6 → 5) : on retire ceux devenus « spare »
        let d = raid_detail(&md).await;
        for m in d.members.iter() {
            if m["state"].as_str().unwrap_or("").contains("spare") && to == "5" && from == "6" {
                let dev = m["device"].as_str().unwrap_or("").to_string();
                let _ = cmd::run("mdadm", &["--manage", &md, "--remove", &dev]).await;
                let _ = cmd::run("mdadm", &["--zero-superblock", &dev]).await;
                let disk = dev.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('p').to_string();
                pool.devices.retain(|x| x != &disk && !dev.starts_with(x.as_str()));
            }
        }
        save_pool(&st2, &pool).map_err(|e| anyhow::anyhow!(e.message))?;
        jobs.progress(&jid, 97.0, "agrandissement du système de fichiers");
        grow_pool(&pool).await?;
        save_mdadm_conf().await;
        let _ = std::fs::remove_file(&backup);
        Ok(format!("Le volume « {} » est maintenant en RAID {} sur {} disques", pool.name, pool.level.clone().unwrap_or_default(), pool.devices.len()))
    });
    Ok(Json(json!({ "job": job })))
}

// ---------------------------------------------------------------- ajout / remplacement / maintenance

#[derive(Deserialize)]
struct AddReq {
    devices: Vec<String>,
    spare: Option<bool>,
}

async fn add_disks(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<AddReq>) -> ApiResult<Json<Value>> {
    let mut p = load_pool(&st, &name)?;
    ensure_free(&st, &r.devices).await?;
    match p.kind.as_str() {
        "merge" => {
            for (i, d) in r.devices.iter().enumerate() {
                let part = prepare_disk(d, false).await?;
                mkfs(&p.fs, &part, &format!("{}{}", &p.name.chars().take(9).collect::<String>(), p.devices.len() + i)).await?;
            }
            p.devices.extend(r.devices.clone());
            save_pool(&st, &p)?;
            let _ = cmd::run("umount", &["-l", &p.mountpoint]).await;
            apply_mounts(&st).await?;
            Ok(Json(json!({ "ok": true })))
        }
        "raid" if r.spare == Some(true) => {
            let md = p.md_dev.clone().unwrap_or_default();
            for d in &r.devices {
                let part = prepare_disk(d, true).await?;
                cmd::run("mdadm", &["--manage", &md, "--add-spare", &part]).await?;
                p.devices.push(d.clone());
            }
            save_pool(&st, &p)?;
            save_mdadm_conf().await;
            Ok(Json(json!({ "ok": true })))
        }
        "raid" => {
            // même niveau : délégué à la migration
            let lvl = p.level.clone().unwrap_or_default();
            migrate(AdminUser(_a.0), State(st), Path(name), Json(MigrateReq { to: lvl, add: r.devices })).await
        }
        _ => Err(ApiError::bad("un disque simple ne peut pas être agrandi : créez un volume « fusion » ou RAID")),
    }
}

#[derive(Deserialize)]
struct ReplaceReq {
    old: String,
    new: String,
}

async fn replace_disk(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<ReplaceReq>) -> ApiResult<Json<Value>> {
    let mut p = load_pool(&st, &name)?;
    let md = p.md_dev.clone().ok_or_else(|| ApiError::bad("remplacement possible uniquement sur un RAID"))?;
    ensure_free(&st, &[r.new.clone()]).await?;
    let old_part = part_path(&safe_dev(&r.old)?, 1);
    let new_part = prepare_disk(&r.new, true).await?;
    let detail = raid_detail(&md).await;
    let old_failed = detail.members.iter().any(|m| m["device"] == old_part && m["state"].as_str().unwrap_or("").contains("faulty"))
        || !detail.members.iter().any(|m| m["device"] == old_part);
    if old_failed {
        let _ = cmd::run("mdadm", &["--manage", &md, "--remove", &old_part]).await;
        cmd::run("mdadm", &["--manage", &md, "--add", &new_part]).await?;
    } else {
        // remplacement à chaud : le nouveau disque est reconstruit avant de retirer l'ancien
        cmd::run("mdadm", &["--manage", &md, "--add", &new_part, "--replace", &old_part, "--with", &new_part]).await?;
    }
    p.devices.retain(|d| d != &r.old);
    p.devices.push(r.new.clone());
    save_pool(&st, &p)?;
    save_mdadm_conf().await;
    Ok(Json(json!({ "ok": true, "message": "Reconstruction lancée, suivez la progression dans le volume." })))
}

#[derive(Deserialize)]
struct Maint {
    action: String, // check | repair | idle
}

async fn maintenance(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(m): Json<Maint>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    let md = p.md_dev.ok_or_else(|| ApiError::bad("pas un RAID"))?;
    if !["check", "repair", "idle"].contains(&m.action.as_str()) {
        return Err(ApiError::bad("action inconnue"));
    }
    std::fs::write(format!("/sys/block/{}/md/sync_action", md_name(&md)), &m.action)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Wipe {
    device: String,
}

async fn wipe_disk(_a: AdminUser, State(st): State<AppState>, Json(w): Json<Wipe>) -> ApiResult<Json<Value>> {
    ensure_free(&st, &[w.device.clone()]).await?;
    let _ = cmd::run("wipefs", &["-a", &w.device]).await;
    cmd::run("sgdisk", &["--zap-all", &w.device]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn pool_detail(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    let detail = match &p.md_dev { Some(md) => serde_json::to_value(raid_detail(md).await)?, None => Value::Null };
    let (size, used) = df(&p.mountpoint).await;
    Ok(Json(json!({ "pool": p, "raid": detail, "size": size, "used": used })))
}

pub fn pool_exists(st: &AppState, name: &str) -> bool {
    st.db().query_row("SELECT 1 FROM pools WHERE name=?1", [name], |_| Ok(())).optional().ok().flatten().is_some()
}

// ---------------------------------------------------------------- cache SSD (lvmcache / dm-cache)

async fn cache_stats(p: &Pool) -> Value {
    let lv = format!("{}/data", vg_name(p));
    let out = cmd::run("lvs", &["--reportformat", "json", "--units", "b", "--nosuffix", "-o",
        "lv_name,cache_mode,cache_used_blocks,cache_total_blocks,cache_dirty_blocks,cache_read_hits,cache_read_misses,cache_write_hits,cache_write_misses,lv_size", &lv]).await.unwrap_or_default();
    let v: Value = serde_json::from_str(&out).unwrap_or(json!({}));
    let r = &v["report"][0]["lv"][0];
    let n = |k: &str| r[k].as_str().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let reads = n("cache_read_hits") + n("cache_read_misses");
    let writes = n("cache_write_hits") + n("cache_write_misses");
    json!({
        "mode": r["cache_mode"],
        "used_pct": if n("cache_total_blocks") > 0.0 { n("cache_used_blocks") / n("cache_total_blocks") * 100.0 } else { 0.0 },
        "dirty_blocks": n("cache_dirty_blocks"),
        "read_hit_pct": if reads > 0.0 { n("cache_read_hits") / reads * 100.0 } else { 0.0 },
        "write_hit_pct": if writes > 0.0 { n("cache_write_hits") / writes * 100.0 } else { 0.0 },
    })
}

#[derive(Deserialize)]
struct CacheReq {
    /// 1 SSD, ou 2 SSD (mis en miroir automatiquement, conseillé en écriture différée)
    devices: Vec<String>,
    /// writethrough (sûr : accélère les lectures) | writeback (lectures + écritures, nécessite un SSD fiable)
    mode: String,
    /// taille en Go (0 = tout le SSD)
    #[serde(default)]
    size_gb: u64,
}

async fn add_cache(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<CacheReq>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    if !p.lvm {
        return Err(ApiError::bad("ce volume a été créé sans LVM : le cache SSD n'est possible que sur les volumes RAID / disque simple créés par cette version"));
    }
    if p.cache.is_some() {
        return Err(ApiError::bad("ce volume a déjà un cache"));
    }
    if r.devices.is_empty() || r.devices.len() > 2 {
        return Err(ApiError::bad("choisissez 1 ou 2 SSD"));
    }
    if r.mode != "writethrough" && r.mode != "writeback" {
        return Err(ApiError::bad("mode inconnu"));
    }
    if r.mode == "writeback" && r.devices.len() < 2 && p.level.as_deref() != Some("0") {
        // autorisé, mais l'interface l'a signalé : la panne du SSD unique ferait perdre les écritures en attente
    }
    ensure_free(&st, &r.devices).await?;
    let disks = list_disks(&st).await?;
    for d in &r.devices {
        if let Some(x) = disks.iter().find(|x| &x.path == d) {
            if x.rotational {
                return Err(ApiError::bad(format!("{d} n'est pas un SSD : un cache sur disque dur n'accélérerait rien")));
            }
        }
    }
    let st2 = st.clone();
    let job = st.jobs.spawn("storage", &format!("Cache SSD pour « {name} »"), move |jobs, jid| async move {
        let mut p = p;
        let vg = vg_name(&p);
        jobs.progress(&jid, 10.0, "préparation du SSD");
        let mut parts = vec![];
        for d in &r.devices {
            parts.push(prepare_disk(d, r.devices.len() > 1).await?);
        }
        let (pv, md) = if parts.len() == 2 {
            let md = format!("/dev/md/{}-cache", p.name);
            cmd::run_owned("mdadm", &["--create".into(), md.clone(), "--run".into(), "--level=1".into(), "--raid-devices=2".into(),
                "--metadata=1.2".into(), format!("--name={}-cache", p.name), "--homehost=any".into(), parts[0].clone(), parts[1].clone()]).await?;
            save_mdadm_conf().await;
            (md.clone(), Some(md))
        } else {
            (parts[0].clone(), None)
        };
        jobs.progress(&jid, 40.0, "ajout au groupe LVM");
        cmd::run("pvcreate", &["-ff", "-y", &pv]).await?;
        cmd::run("vgextend", &["-y", &vg, &pv]).await?;
        let size = if r.size_gb > 0 { format!("{}G", r.size_gb) } else { String::new() };
        let mut args: Vec<String> = vec!["-y".into(), "-n".into(), "cache".into()];
        if size.is_empty() { args.extend(["-l".into(), "100%PVS".into()]); } else { args.extend(["-L".into(), size]); }
        args.extend([vg.clone(), pv.clone()]);
        cmd::run_owned("lvcreate", &args).await?;
        jobs.progress(&jid, 70.0, "activation du cache");
        cmd::run("lvconvert", &["-y", "--type", "cache", "--cachevol", "cache", "--cachemode", &r.mode, &format!("{vg}/data")]).await?;
        p.cache = Some(json!({ "devices": r.devices, "mode": r.mode, "md": md, "pv": pv }));
        save_pool(&st2, &p).map_err(|e| anyhow::anyhow!(e.message))?;
        Ok(format!("Cache SSD actif sur « {} » ({})", p.name, if r.mode == "writeback" { "lectures + écritures" } else { "lectures" }))
    });
    Ok(Json(json!({ "job": job })))
}

async fn remove_cache_inner(p: &Pool) -> anyhow::Result<()> {
    let vg = vg_name(p);
    // vide les écritures en attente sur les disques puis détache le cache
    cmd::run("lvconvert", &["-y", "--uncache", &format!("{vg}/data")]).await?;
    if let Some(c) = &p.cache {
        if let Some(pv) = c["pv"].as_str() {
            let _ = cmd::run("vgreduce", &[&vg, pv]).await;
            let _ = cmd::run("pvremove", &["-ff", "-y", pv]).await;
        }
        if let Some(md) = c["md"].as_str() {
            let _ = cmd::run("mdadm", &["--stop", md]).await;
        }
        for d in c["devices"].as_array().cloned().unwrap_or_default() {
            if let Some(d) = d.as_str() {
                let _ = cmd::run("mdadm", &["--zero-superblock", &part_path(d, 1)]).await;
                let _ = cmd::run("wipefs", &["-a", d]).await;
            }
        }
    }
    save_mdadm_conf().await;
    Ok(())
}

async fn remove_cache(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let p = load_pool(&st, &name)?;
    if p.cache.is_none() {
        return Err(ApiError::bad("pas de cache sur ce volume"));
    }
    let st2 = st.clone();
    let job = st.jobs.spawn("storage", &format!("Retrait du cache de « {name} »"), move |_j, _jid| async move {
        let mut p = p;
        remove_cache_inner(&p).await?;
        p.cache = None;
        save_pool(&st2, &p).map_err(|e| anyhow::anyhow!(e.message))?;
        Ok("Cache retiré, le SSD est libre".into())
    });
    Ok(Json(json!({ "job": job })))
}

// ---------------------------------------------------------------- cache RAM

/// Linux utilise déjà toute la RAM libre comme cache de lecture. On règle ici combien
/// d'écritures peuvent être gardées en RAM avant d'aller sur les disques, la lecture anticipée
/// et le cache de bandes des RAID 5/6 (gros gain en écriture).
#[derive(Serialize, Deserialize, Clone)]
pub struct RamCache {
    /// prudent | equilibre | performance
    pub profile: String,
    /// lecture anticipée en Ko (128 à 16384)
    pub readahead_kb: u32,
    /// cache de bandes RAID 5/6 (256 à 32768)
    pub stripe_cache: u32,
}

impl Default for RamCache {
    fn default() -> Self {
        RamCache { profile: "equilibre".into(), readahead_kb: 4096, stripe_cache: 4096 }
    }
}

fn load_ram(st: &AppState) -> RamCache {
    crate::db::get_setting(&st.db(), "ramcache").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub async fn apply_tuning(st: &AppState) {
    if st.cfg.dev_mode {
        return;
    }
    let c = load_ram(st);
    let (ratio, bg, expire) = match c.profile.as_str() {
        "prudent" => (5, 2, 1500),
        "performance" => (40, 10, 6000),
        _ => (20, 10, 3000),
    };
    let set = |k: &str, v: String| { let _ = std::fs::write(format!("/proc/sys/vm/{k}"), v); };
    set("dirty_ratio", ratio.to_string());
    set("dirty_background_ratio", bg.to_string());
    set("dirty_expire_centisecs", expire.to_string());
    set("vfs_cache_pressure", "50".into());
    for p in load_pools(st) {
        if let Some(dev) = data_dev(&p) {
            let _ = cmd::run("blockdev", &["--setra", &(c.readahead_kb * 2).to_string(), &dev]).await;
        }
        if let (Some(md), Some(l)) = (&p.md_dev, &p.level) {
            if l == "5" || l == "6" {
                let _ = std::fs::write(format!("/sys/block/{}/md/stripe_cache_size", md_name(md)), c.stripe_cache.to_string());
            }
        }
    }
}

async fn get_ram(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mi = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let g = |k: &str| mi.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024;
    let raid56 = load_pools(&st).iter().filter(|p| matches!(p.level.as_deref(), Some("5") | Some("6"))).map(|p| p.devices.len() as u64).sum::<u64>();
    let c = load_ram(&st);
    Ok(Json(json!({
        "config": c,
        "page_cache": g("Cached:") + g("Buffers:"),
        "dirty": g("Dirty:"),
        "writeback": g("Writeback:"),
        "mem_total": g("MemTotal:"),
        "stripe_cache_ram": c.stripe_cache as u64 * 4096 * raid56,
    })))
}

async fn put_ram(_a: AdminUser, State(st): State<AppState>, Json(c): Json<RamCache>) -> ApiResult<Json<Value>> {
    if !["prudent", "equilibre", "performance"].contains(&c.profile.as_str()) || !(128..=16384).contains(&c.readahead_kb) || !(256..=32768).contains(&c.stripe_cache) {
        return Err(ApiError::bad("valeurs invalides"));
    }
    crate::db::set_setting(&st.db(), "ramcache", &serde_json::to_string(&c)?)?;
    apply_tuning(&st).await;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- tests de vitesse (non destructifs)

fn parse_dd(out: &str) -> f64 {
    // « 1073741824 bytes (1,1 GB, 1,0 GiB) copied, 4,2 s, 256 MB/s » → octets/s
    let l = out.lines().rev().find(|l| l.contains("copied") || l.contains("copiés")).unwrap_or("");
    let bytes = l.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    let secs = l.split(',').rev().nth(1).map(|x| x.trim().trim_end_matches(" s").replace(',', ".")).and_then(|x| x.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()));
    // les virgules décimales en français cassent le découpage : repli sur le débit affiché
    match secs {
        Some(s) if s > 0.0 && bytes > 0.0 => bytes / s,
        _ => {
            let w: Vec<&str> = l.split_whitespace().collect();
            let n = w.len();
            if n >= 2 {
                let v = w[n - 2].replace(',', ".").parse::<f64>().unwrap_or(0.0);
                v * match w[n - 1] { "GB/s" => 1e9, "MB/s" => 1e6, "kB/s" => 1e3, _ => 1.0 }
            } else { 0.0 }
        }
    }
}

async fn bench_disk(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let d = list_disks(&st).await?.into_iter().find(|d| d.name == name).ok_or_else(|| ApiError::not_found("disque introuvable"))?;
    if st.cfg.dev_mode {
        return Ok(Json(json!({ "read": 210_000_000u64, "note": "mode dev" })));
    }
    // lecture séquentielle directe de 1 Gio (aucune écriture sur un disque brut : ce serait destructeur)
    let out2 = tokio::process::Command::new("dd").args([&format!("if={}", d.path), "of=/dev/null", "bs=4M", "count=256", "iflag=direct"]).env("LC_ALL", "C").output().await.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default();
    Ok(Json(json!({ "read": parse_dd(&out2) as u64 })))
}

async fn bench_pool(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let mount = if name == "DATA" { st.cfg.data_root.clone() } else { load_pool(&st, &name)?.mountpoint };
    if st.cfg.dev_mode {
        return Ok(Json(json!({ "write": 180_000_000u64, "read": 230_000_000u64, "note": "mode dev" })));
    }
    let f = format!("{mount}/.nasbyoni-bench");
    let run = |args: Vec<String>| async move {
        tokio::process::Command::new("dd").args(&args).env("LC_ALL", "C").output().await.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default()
    };
    let w = run(vec!["if=/dev/zero".into(), format!("of={f}"), "bs=4M".into(), "count=256".into(), "oflag=direct".into(), "conv=fsync".into()]).await;
    let _ = cmd::run("sh", &["-c", "sync; echo 3 > /proc/sys/vm/drop_caches"]).await;
    let r = run(vec![format!("if={f}"), "of=/dev/null".into(), "bs=4M".into(), "iflag=direct".into()]).await;
    let _ = std::fs::remove_file(&f);
    Ok(Json(json!({ "write": parse_dd(&w) as u64, "read": parse_dd(&r) as u64 })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/storage/disks", get(get_disks))
        .route("/storage/disks/:name/smart", get(smart).post(smart_test))
        .route("/storage/wipe", post(wipe_disk))
        .route("/storage/advisor", post(advisor))
        .route("/storage/pools", get(get_pools).post(create_pool))
        .route("/storage/pools/:name", get(pool_detail).delete(delete_pool))
        .route("/storage/pools/:name/plan", post(plan_migration))
        .route("/storage/pools/:name/migrate", post(migrate))
        .route("/storage/pools/:name/add", post(add_disks))
        .route("/storage/pools/:name/replace", post(replace_disk))
        .route("/storage/pools/:name/maintenance", post(maintenance))
        .route("/storage/pools/:name/cache", post(add_cache).delete(remove_cache))
        .route("/storage/ramcache", get(get_ram).put(put_ram))
        .route("/storage/disks/:name/bench", post(bench_disk))
        .route("/storage/pools/:name/bench", post(bench_pool))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dd_parse() {
        let v = parse_dd("256+0 records in\n256+0 records out\n1073741824 bytes (1.1 GB, 1.0 GiB) copied, 4.0 s, 268 MB/s\n");
        assert!((v - 268435456.0).abs() < 1.0);
    }
    #[test]
    fn plans() {
        assert!(plan("5", 3, "6", &["/dev/sdd".into()]).is_ok());
        assert!(plan("5", 3, "6", &[]).is_err());
        assert_eq!(plan("1", 2, "6", &["/dev/a".into(), "/dev/b".into()]).unwrap().len(), 3);
        assert!(plan("10", 4, "5", &[]).is_err());
        assert_eq!(plan("6", 5, "5", &[]).unwrap().len(), 1);
        let o = advise(&[4_000, 4_000, 4_000, 4_000, 4_000]);
        assert!(o.iter().any(|x| x.recommended && x.level.as_deref() == Some("6")));
    }
}
