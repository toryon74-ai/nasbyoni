//! Matériel détaillé : processeur, mémoire (barrettes), carte mère / BIOS, cartes graphiques,
//! toutes les sondes (températures, ventilateurs, tensions, consommation), disques, processus.

use crate::{auth::AuthUser, cmd, error::ApiResult, state::AppState};
use axum::{extract::State, routing::get, Json, Router};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default().trim().to_string()
}
fn num(p: &str) -> Option<f64> {
    read(p).parse().ok()
}

// ---------------------------------------------------------------- sondes hwmon

/// Toutes les puces hwmon : températures (°C), ventilateurs (tr/min), tensions (V), puissance (W).
pub fn sensors() -> Vec<Value> {
    let mut chips = vec![];
    let Ok(dir) = std::fs::read_dir("/sys/class/hwmon") else { return chips };
    let mut paths: Vec<_> = dir.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let base = p.to_string_lossy().to_string();
        let name = read(&format!("{base}/name"));
        let device = std::fs::read_link(format!("{base}/device"))
            .ok()
            .and_then(|l| l.file_name().map(|f| f.to_string_lossy().to_string()))
            .unwrap_or_default();
        let mut temps = vec![];
        let mut fans = vec![];
        let mut volts = vec![];
        let mut power = vec![];
        let mut files: Vec<String> = std::fs::read_dir(&p)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        files.sort_by(|a, b| natural(a).cmp(&natural(b)));
        for f in files {
            let Some(stem) = f.strip_suffix("_input") else {
                if let Some(stem) = f.strip_suffix("_average") {
                    if stem.starts_with("power") {
                        if let Some(v) = num(&format!("{base}/{f}")) {
                            let label = label_of(&base, stem, "Puissance");
                            power.push(json!({ "label": label, "value": v / 1e6 }));
                        }
                    }
                }
                continue;
            };
            let Some(v) = num(&format!("{base}/{f}")) else { continue };
            if stem.starts_with("temp") {
                if v <= -273000.0 || v == 0.0 {
                    continue;
                }
                temps.push(json!({
                    "label": label_of(&base, stem, &name),
                    "value": v / 1000.0,
                    "max": num(&format!("{base}/{stem}_max")).map(|x| x / 1000.0),
                    "crit": num(&format!("{base}/{stem}_crit")).map(|x| x / 1000.0),
                }));
            } else if stem.starts_with("fan") {
                fans.push(json!({ "label": label_of(&base, stem, "Ventilateur"), "rpm": v }));
            } else if stem.starts_with("in") {
                volts.push(json!({ "label": label_of(&base, stem, "Tension"), "value": v / 1000.0 }));
            } else if stem.starts_with("power") {
                power.push(json!({ "label": label_of(&base, stem, "Puissance"), "value": v / 1e6 }));
            }
        }
        if temps.is_empty() && fans.is_empty() && volts.is_empty() && power.is_empty() {
            continue;
        }
        chips.push(json!({
            "chip": name, "device": device, "kind": chip_kind(&name),
            "temps": temps, "fans": fans, "volts": volts, "power": power,
        }));
    }
    chips
}

fn natural(s: &str) -> (String, u32) {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    (s.chars().filter(|c| !c.is_ascii_digit()).collect(), d.parse().unwrap_or(0))
}

fn label_of(base: &str, stem: &str, fallback: &str) -> String {
    let l = read(&format!("{base}/{stem}_label"));
    if l.is_empty() {
        let n: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
        format!("{fallback} {n}")
    } else {
        l
    }
}

fn chip_kind(name: &str) -> &'static str {
    match name {
        "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" => "cpu",
        "amdgpu" | "nouveau" | "radeon" | "i915" | "xe" => "gpu",
        "nvme" | "drivetemp" => "disk",
        "acpitz" | "pch_cannonlake" | "pch_skylake" => "board",
        n if n.starts_with("nct") || n.starts_with("it87") || n.starts_with("f71") || n.starts_with("w83") => "board",
        n if n.contains("wifi") || n.starts_with("iwl") || n.starts_with("mt7") => "network",
        "BAT0" | "BAT1" => "battery",
        _ => "other",
    }
}

/// Température CPU la plus haute (pour les graphiques).
pub fn cpu_temp(chips: &[Value]) -> Option<f64> {
    chips
        .iter()
        .filter(|c| c["kind"] == "cpu")
        .flat_map(|c| c["temps"].as_array().cloned().unwrap_or_default())
        .filter_map(|t| t["value"].as_f64())
        .fold(None, |m, v| Some(m.map_or(v, |x: f64| x.max(v))))
        .or_else(|| {
            // repli : zones thermiques ACPI
            std::fs::read_dir("/sys/class/thermal").ok()?.flatten().filter_map(|z| num(&format!("{}/temp", z.path().display()))).map(|v| v / 1000.0).reduce(f64::max)
        })
}

// ---------------------------------------------------------------- informations statiques (mises en cache)

fn static_cache() -> &'static Mutex<Option<(Instant, Value)>> {
    static C: OnceLock<Mutex<Option<(Instant, Value)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

async fn cpu_static() -> Value {
    let lscpu: Value = cmd::run("lscpu", &["-J"]).await.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    let mut m: HashMap<String, String> = HashMap::new();
    fn walk(v: &Value, m: &mut HashMap<String, String>) {
        for e in v.as_array().cloned().unwrap_or_default() {
            if let (Some(k), Some(d)) = (e["field"].as_str(), e["data"].as_str()) {
                m.insert(k.trim_end_matches(':').to_string(), d.to_string());
            }
            walk(&e["children"], m);
        }
    }
    walk(&lscpu["lscpu"], &mut m);
    let g = |k: &str| m.get(k).cloned().unwrap_or_default();
    let flags = g("Flags");
    let threads: usize = g("CPU(s)").parse().unwrap_or(0);
    let tpc: usize = g("Thread(s) per core").parse().unwrap_or(1).max(1);
    let sockets: usize = g("Socket(s)").parse().unwrap_or(1).max(1);
    let cps: usize = g("Core(s) per socket").parse().unwrap_or(threads / tpc / sockets);
    let microcode = read("/proc/cpuinfo").lines().find(|l| l.starts_with("microcode")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string()).unwrap_or_default();
    json!({
        "model": g("Model name"),
        "vendor": g("Vendor ID"),
        "architecture": g("Architecture"),
        "sockets": sockets,
        "cores": cps * sockets,
        "threads": threads,
        "max_mhz": g("CPU max MHz").parse::<f64>().ok(),
        "min_mhz": g("CPU min MHz").parse::<f64>().ok(),
        "l1d": g("L1d cache"), "l1i": g("L1i cache"), "l2": g("L2 cache"), "l3": g("L3 cache"),
        "virtualization": if flags.contains(" vmx") { "Intel VT-x" } else if flags.contains(" svm") { "AMD-V" } else { "" },
        "aes": flags.contains(" aes"), "avx2": flags.contains(" avx2"), "avx512": flags.contains(" avx512f"),
        "governor": read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        "driver": read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver"),
        "microcode": microcode,
        "numa_nodes": g("NUMA node(s)"),
    })
}

async fn memory_modules() -> Vec<Value> {
    let out = cmd::run("dmidecode", &["-t", "17"]).await.unwrap_or_default();
    let mut mods = vec![];
    for block in out.split("\n\n") {
        if !block.contains("Memory Device") {
            continue;
        }
        let mut m: HashMap<&str, String> = HashMap::new();
        for l in block.lines() {
            if let Some((k, v)) = l.trim().split_once(':') {
                m.insert(k.trim(), v.trim().to_string());
            }
        }
        let size = m.get("Size").cloned().unwrap_or_default();
        let empty = size.is_empty() || size.contains("No Module") || size == "0";
        mods.push(json!({
            "slot": m.get("Locator").cloned().unwrap_or_default(),
            "bank": m.get("Bank Locator").cloned().unwrap_or_default(),
            "size": if empty { String::new() } else { size },
            "type": m.get("Type").cloned().unwrap_or_default(),
            "speed": m.get("Speed").cloned().unwrap_or_default(),
            "configured_speed": m.get("Configured Memory Speed").cloned().unwrap_or_default(),
            "manufacturer": m.get("Manufacturer").cloned().unwrap_or_default(),
            "part": m.get("Part Number").cloned().unwrap_or_default(),
            "form": m.get("Form Factor").cloned().unwrap_or_default(),
            "voltage": m.get("Configured Voltage").cloned().unwrap_or_default(),
            "ecc": m.get("Total Width") != m.get("Data Width"),
            "empty": empty,
        }));
    }
    mods
}

fn dmi() -> Value {
    let d = |k: &str| read(&format!("/sys/class/dmi/id/{k}"));
    json!({
        "system_vendor": d("sys_vendor"), "system_product": d("product_name"), "system_version": d("product_version"),
        "board_vendor": d("board_vendor"), "board_name": d("board_name"), "board_version": d("board_version"),
        "bios_vendor": d("bios_vendor"), "bios_version": d("bios_version"), "bios_date": d("bios_date"),
        "chassis": d("chassis_type"),
        "boot_mode": if std::path::Path::new("/sys/firmware/efi").exists() { "UEFI" } else { "BIOS" },
        "secure_boot": read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").len() > 0,
    })
}

async fn static_info() -> Value {
    if let Some((t, v)) = static_cache().lock().unwrap().as_ref() {
        if t.elapsed() < Duration::from_secs(600) {
            return v.clone();
        }
    }
    let v = json!({
        "cpu": cpu_static().await,
        "memory_modules": memory_modules().await,
        "board": dmi(),
        "kernel": cmd::run("uname", &["-r"]).await.unwrap_or_default().trim(),
        "os": crate::system::os_version(),
    });
    *static_cache().lock().unwrap() = Some((Instant::now(), v.clone()));
    v
}

// ---------------------------------------------------------------- cartes graphiques

pub async fn gpus() -> Vec<Value> {
    let mut out = vec![];
    // NVIDIA (pilote propriétaire) : nvidia-smi
    let nv = if cmd::which("nvidia-smi") {
        cmd::run("nvidia-smi", &["--query-gpu=pci.bus_id,name,temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw,power.limit,fan.speed,clocks.gr,clocks.max.gr,driver_version", "--format=csv,noheader,nounits"]).await.unwrap_or_default()
    } else {
        String::new()
    };
    let mut nv_rows: HashMap<String, Vec<String>> = HashMap::new();
    for l in nv.lines() {
        let c: Vec<String> = l.split(',').map(|s| s.trim().to_string()).collect();
        if let Some(bus) = c.first() {
            // 00000000:01:00.0 -> 0000:01:00.0
            let short = bus.to_lowercase();
            let short = short.get(short.len().saturating_sub(12)..).unwrap_or(&short).to_string();
            nv_rows.insert(short, c);
        }
    }
    let Ok(dir) = std::fs::read_dir("/sys/bus/pci/devices") else { return out };
    for e in dir.flatten() {
        let p = e.path().to_string_lossy().to_string();
        let class = read(&format!("{p}/class"));
        if !(class.starts_with("0x0300") || class.starts_with("0x0302") || class.starts_with("0x0380")) {
            continue;
        }
        let addr = e.file_name().to_string_lossy().to_string();
        let vendor_id = read(&format!("{p}/vendor"));
        let vendor = match vendor_id.as_str() { "0x10de" => "NVIDIA", "0x1002" => "AMD", "0x8086" => "Intel", "0x1a03" => "ASPEED", _ => "Autre" };
        let driver = std::fs::read_link(format!("{p}/driver")).ok().and_then(|l| l.file_name().map(|f| f.to_string_lossy().to_string())).unwrap_or_default();
        let name = cmd::run("lspci", &["-s", &addr, "-mm"]).await.ok()
            .and_then(|l| { let parts: Vec<&str> = l.split('"').collect(); parts.get(5).map(|s| format!("{} {}", parts.get(3).unwrap_or(&""), s)) })
            .unwrap_or_else(|| format!("GPU {addr}"));
        let mut g = json!({ "address": addr, "vendor": vendor, "name": name.trim(), "driver": driver, "passthrough": driver == "vfio-pci" });
        // DRM : fréquences / charge / VRAM (amdgpu, i915, xe)
        if let Ok(drm) = std::fs::read_dir(format!("{p}/drm")) {
            for c in drm.flatten() {
                let cn = c.file_name().to_string_lossy().to_string();
                if !cn.starts_with("card") { continue; }
                let cp = format!("/sys/class/drm/{cn}");
                if let Some(v) = num(&format!("{cp}/gt_cur_freq_mhz")) { g["freq_mhz"] = json!(v); }
                if let Some(v) = num(&format!("{cp}/gt_max_freq_mhz")) { g["max_freq_mhz"] = json!(v); }
            }
        }
        if let Some(v) = num(&format!("{p}/gpu_busy_percent")) { g["util"] = json!(v); }
        if let Some(v) = num(&format!("{p}/mem_info_vram_used")) { g["vram_used"] = json!(v); }
        if let Some(v) = num(&format!("{p}/mem_info_vram_total")) { g["vram_total"] = json!(v); }
        if let Ok(hw) = std::fs::read_dir(format!("{p}/hwmon")) {
            for h in hw.flatten() {
                let hp = h.path().to_string_lossy().to_string();
                if let Some(v) = num(&format!("{hp}/temp1_input")) { g["temp"] = json!(v / 1000.0); }
                if let Some(v) = num(&format!("{hp}/power1_average")).or_else(|| num(&format!("{hp}/power1_input"))) { g["power"] = json!(v / 1e6); }
                if let Some(v) = num(&format!("{hp}/fan1_input")) { g["fan_rpm"] = json!(v); }
            }
        }
        if let Some(c) = nv_rows.get(&addr.to_lowercase()) {
            let f = |i: usize| c.get(i).and_then(|s| s.parse::<f64>().ok());
            g["name"] = json!(c.get(1).cloned().unwrap_or_default());
            g["temp"] = json!(f(2)); g["util"] = json!(f(3));
            g["vram_used"] = json!(f(4).map(|x| x * 1048576.0)); g["vram_total"] = json!(f(5).map(|x| x * 1048576.0));
            g["power"] = json!(f(6)); g["power_limit"] = json!(f(7)); g["fan_percent"] = json!(f(8));
            g["freq_mhz"] = json!(f(9)); g["max_freq_mhz"] = json!(f(10)); g["driver_version"] = json!(c.get(11));
        }
        out.push(g);
    }
    out
}

// ---------------------------------------------------------------- disques (température SMART en cache)

fn disk_cache() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
    static C: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

pub async fn disk_health(name: &str) -> Value {
    if let Some((t, v)) = disk_cache().lock().unwrap().get(name) {
        if t.elapsed() < Duration::from_secs(120) {
            return v.clone();
        }
    }
    // -n standby : ne réveille pas un disque endormi
    let (_, out, _) = cmd::try_run("smartctl", &["-j", "-n", "standby", "-A", "-H", "-i", &format!("/dev/{name}")]).await;
    let s: Value = serde_json::from_str(&out).unwrap_or(json!({}));
    let asleep = s["power_mode"].as_str().map(|m| m.contains("STANDBY")).unwrap_or(false) || s["smartctl"]["exit_status"].as_i64() == Some(2);
    let v = json!({
        "temp": s["temperature"]["current"], "passed": s["smart_status"]["passed"],
        "hours": s["power_on_time"]["hours"], "asleep": asleep,
        "rpm": s["rotation_rate"], "interface": s["interface_speed"]["current"]["string"],
        "wear": s["nvme_smart_health_information_log"]["percentage_used"],
    });
    disk_cache().lock().unwrap().insert(name.to_string(), (Instant::now(), v.clone()));
    v
}

async fn processes() -> Vec<Value> {
    let out = cmd::run("ps", &["-eo", "pid,user,pcpu,pmem,rss,etimes,comm", "--sort=-pcpu", "--no-headers"]).await.unwrap_or_default();
    out.lines()
        .take(25)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() < 7 { return None; }
            Some(json!({
                "pid": c[0], "user": c[1], "cpu": c[2].parse::<f64>().unwrap_or(0.0), "mem": c[3].parse::<f64>().unwrap_or(0.0),
                "rss": c[4].parse::<u64>().unwrap_or(0) * 1024, "uptime": c[5].parse::<u64>().unwrap_or(0), "name": c[6..].join(" "),
            }))
        })
        .collect()
}

async fn hardware(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let stat = static_info().await;
    let chips = sensors();
    let disks = crate::storage::list_disks(&st).await.unwrap_or_default();
    let mut dv = vec![];
    for d in disks {
        let h = disk_health(&d.name).await;
        dv.push(json!({ "name": d.name, "path": d.path, "model": d.model, "size": d.size, "kind": d.kind, "pool": d.pool, "system": d.system, "health": h }));
    }
    let snap = st.stats.lock().unwrap().clone();
    let containers = cmd::run("docker", &["ps", "-q"]).await.map(|o| o.lines().count()).unwrap_or(0);
    let vms = crate::vm::virsh(&["list", "--name", "--state-running"]).await.map(|o| o.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0);
    let procs_total = std::fs::read_dir("/proc").map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit())).count()).unwrap_or(0);
    let boot = read("/proc/stat").lines().find(|l| l.starts_with("btime")).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<i64>().ok());
    Ok(Json(json!({
        "static": stat,
        "sensors": chips,
        "gpus": gpus().await,
        "disks": dv,
        "processes": processes().await,
        "counts": { "containers": containers, "vms_running": vms, "processes": procs_total },
        "boot_time": boot,
        "live": snap,
    })))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/system/hardware", get(hardware))
}

/// Oublie la santé en cache d'un disque (après un test SMART, une mise en veille…)
pub fn invalidate_health(name: &str) {
    disk_cache().lock().unwrap().remove(name);
}
