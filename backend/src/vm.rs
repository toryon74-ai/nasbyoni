//! Gestionnaire de machines virtuelles (KVM/QEMU via libvirt), pensé comme VirtualBox :
//! création détaillée, 4 modes réseau (NAT, pont, réseau privé hôte, réseau interne),
//! instantanés, clonage, import VDI/VMDK/VHD/OVA, export, passthrough USB/PCI/GPU,
//! TPM, Secure Boot, et changement d'IP des VM depuis l'interface du NAS.

use crate::{
    auth::AdminUser,
    cmd::{self, safe_name},
    error::{ApiError, ApiResult},
    state::AppState,
    vm_xml::{esc, VmConfig, VmDisk},
};
use axum::{
    extract::{Path, Query, State},
    routing::{delete, get, post, put},
    Json, Router,
};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::Ipv4Addr;

const URI: &str = "qemu:///system";

pub async fn virsh(args: &[&str]) -> anyhow::Result<String> {
    let mut a = vec!["-c", URI];
    a.extend_from_slice(args);
    cmd::run("virsh", &a).await
}

async fn virsh_try(args: &[&str]) -> (i32, String, String) {
    let mut a = vec!["-c", URI];
    a.extend_from_slice(args);
    cmd::try_run("virsh", &a).await
}

pub(crate) fn load_cfg_pub(st: &AppState, name: &str) -> ApiResult<Option<VmConfig>> { load_cfg(st, name) }
pub(crate) fn save_cfg_pub(st: &AppState, c: &VmConfig) -> ApiResult<()> { save_cfg(st, c, false) }
pub(crate) async fn define_pub(st: &AppState, c: &VmConfig) -> anyhow::Result<()> { define(st, c).await }
pub(crate) async fn prepare_disks_pub(st: &AppState, c: &mut VmConfig) -> anyhow::Result<()> { prepare_disks(st, c).await }
pub(crate) async fn ensure_networks_pub(c: &VmConfig) { ensure_networks(c).await }

fn load_cfg(st: &AppState, name: &str) -> ApiResult<Option<VmConfig>> {
    let s: Option<String> = st.db().query_row("SELECT config FROM vms WHERE name=?1", [name], |r| r.get(0)).optional()?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

fn save_cfg(st: &AppState, c: &VmConfig, raw: bool) -> ApiResult<()> {
    st.db().execute(
        "INSERT INTO vms(name,config,raw_xml) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET config=excluded.config, raw_xml=excluded.raw_xml",
        params![c.name, serde_json::to_string(c)?, raw as i64],
    )?;
    Ok(())
}

async fn define(st: &AppState, c: &VmConfig) -> anyhow::Result<()> {
    let f = format!("{}/.{}.xml", st.cfg.vm_dir, c.name);
    std::fs::write(&f, c.to_xml())?;
    let r = virsh(&["define", &f]).await;
    let _ = std::fs::remove_file(&f);
    r?;
    // démarrage simple : libvirt s'en charge. Avec un ordre ou un délai : c'est le NAS qui démarre les VM.
    let libvirt_auto = c.autostart && c.autostart_order == 0 && c.autostart_delay == 0;
    virsh(&["autostart", if libvirt_auto { "" } else { "--disable" }, &c.name].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>()).await.ok();
    Ok(())
}

pub(crate) async fn state_of(name: &str) -> String {
    virsh(&["domstate", name]).await.map(|s| s.trim().to_string()).unwrap_or_else(|_| "inconnu".into())
}

/// Adresses IP de la VM (bail DHCP libvirt, puis agent invité)
pub async fn vm_ips(name: &str) -> Vec<Value> {
    let mut out = vec![];
    for src in ["lease", "agent", "arp"] {
        let (code, txt, _) = virsh_try(&["domifaddr", name, "--source", src]).await;
        if code != 0 { continue; }
        for l in txt.lines().skip(2) {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() >= 4 && c[2] == "ipv4" && !c[3].starts_with("127.") {
                let v = json!({ "iface": c[0], "mac": c[1], "ip": c[3], "source": src });
                if !out.iter().any(|o: &Value| o["ip"] == v["ip"]) { out.push(v); }
            }
        }
        if !out.is_empty() { break; }
    }
    out
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    let names = virsh(&["list", "--all", "--name"]).await.unwrap_or_default();
    let mut v = vec![];
    for n in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let state = state_of(n).await;
        let cfg = load_cfg(&st, n)?;
        let ips = if state == "running" { vm_ips(n).await } else { vec![] };
        v.push(json!({
            "name": n, "state": state, "ips": ips,
            "managed": cfg.is_some(),
            "os_type": cfg.as_ref().map(|c| c.os_type.clone()).unwrap_or_else(|| "other".into()),
            "vcpus": cfg.as_ref().map(|c| c.vcpus()),
            "memory_mb": cfg.as_ref().map(|c| c.memory_mb),
            "description": cfg.as_ref().map(|c| c.description.clone()).unwrap_or_default(),
            "autostart": cfg.as_ref().map(|c| c.autostart).unwrap_or(false),
        }));
    }
    Ok(Json(v))
}

async fn get_vm(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let xml = virsh(&["dumpxml", &name]).await.map_err(|_| ApiError::not_found("VM introuvable"))?;
    let state = state_of(&name).await;
    let snaps = snapshot_list(&name).await;
    let ips = if state == "running" { vm_ips(&name).await } else { vec![] };
    let stats = if state == "running" { virsh(&["domstats", &name]).await.unwrap_or_default() } else { String::new() };
    let mut disks_info = vec![];
    if let Some(c) = load_cfg(&st, &name)? {
        for d in &c.disks {
            if d.passthrough { continue; }
            let (_, out, _) = cmd::try_run("qemu-img", &["info", "--output=json", "-U", &d.path]).await;
            let i: Value = serde_json::from_str(&out).unwrap_or(json!({}));
            disks_info.push(json!({ "path": d.path, "virtual_size": i["virtual-size"], "actual_size": i["actual-size"] }));
        }
    }
    Ok(Json(json!({
        "name": name, "state": state, "config": load_cfg(&st, &name)?, "xml": xml,
        "snapshots": snaps, "ips": ips, "stats": parse_domstats(&stats), "disks": disks_info,
    })))
}

fn parse_domstats(s: &str) -> Value {
    let mut m = serde_json::Map::new();
    for l in s.lines() {
        if let Some((k, v)) = l.trim().split_once('=') {
            if ["cpu.time", "balloon.current", "balloon.rss", "vcpu.current", "net.0.rx.bytes", "net.0.tx.bytes", "block.0.rd.bytes", "block.0.wr.bytes"].contains(&k) {
                m.insert(k.into(), json!(v.parse::<u64>().unwrap_or(0)));
            }
        }
    }
    Value::Object(m)
}

async fn create_disk_file(path: &str, fmt: &str, size_gb: u64) -> anyhow::Result<()> {
    if std::path::Path::new(path).exists() {
        return Ok(());
    }
    let size = format!("{size_gb}G");
    if fmt == "raw" {
        cmd::run("qemu-img", &["create", "-f", "raw", path, &size]).await?;
    } else {
        cmd::run("qemu-img", &["create", "-f", "qcow2", "-o", "preallocation=metadata,lazy_refcounts=on", path, &size]).await?;
    }
    Ok(())
}

async fn prepare_disks(st: &AppState, c: &mut VmConfig) -> anyhow::Result<()> {
    let dir = format!("{}/{}", st.cfg.vm_dir, c.name);
    std::fs::create_dir_all(&dir)?;
    for (i, d) in c.disks.iter_mut().enumerate() {
        if d.passthrough {
            if !d.path.starts_with("/dev/") { anyhow::bail!("disque physique : chemin /dev/... attendu"); }
            continue;
        }
        if d.path.is_empty() {
            let ext = if d.format == "raw" { "img" } else { "qcow2" };
            d.path = format!("{dir}/disk{i}.{ext}");
            // éviter d'écraser un fichier existant
            let mut n = i;
            while std::path::Path::new(&d.path).exists() {
                n += 1;
                d.path = format!("{dir}/disk{n}.{ext}");
            }
        }
        if !d.path.starts_with(&st.cfg.data_root) && !d.path.starts_with(&st.cfg.pools_root) {
            anyhow::bail!("les disques virtuels doivent être dans /DATA ou un volume");
        }
        if d.size_gb == 0 && !std::path::Path::new(&d.path).exists() {
            anyhow::bail!("taille du disque manquante");
        }
        create_disk_file(&d.path, &d.format, d.size_gb).await?;
    }
    Ok(())
}

async fn ensure_networks(c: &VmConfig) {
    for n in &c.nics {
        if n.mode != "bridged" {
            let _ = virsh(&["net-start", &n.network]).await;
            let _ = virsh(&["net-autostart", &n.network]).await;
        }
    }
}

async fn create(_a: AdminUser, State(st): State<AppState>, Json(mut c): Json<VmConfig>) -> ApiResult<Json<Value>> {
    c.name = safe_name(&c.name)?;
    if virsh_try(&["dominfo", &c.name]).await.0 == 0 {
        return Err(ApiError::bad("une VM porte déjà ce nom"));
    }
    if c.memory_mb < 128 { return Err(ApiError::bad("128 Mo de RAM minimum")); }
    c.normalize();
    prepare_disks(&st, &mut c).await?;
    ensure_networks(&c).await;
    define(&st, &c).await?;
    save_cfg(&st, &c, false)?;
    Ok(Json(json!({ "ok": true, "config": c })))
}

async fn update(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(mut c): Json<VmConfig>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let old = load_cfg(&st, &name)?;
    c.name = name.clone();
    if let Some(o) = &old { if c.uuid.is_empty() { c.uuid = o.uuid.clone(); } }
    c.normalize();
    let running = state_of(&name).await == "running";
    // agrandissement des disques existants (VM éteinte)
    if let Some(o) = &old {
        for d in &c.disks {
            if let Some(od) = o.disks.iter().find(|x| x.path == d.path) {
                if d.size_gb > od.size_gb && !d.passthrough {
                    if running { return Err(ApiError::bad("éteignez la VM pour agrandir un disque")); }
                    cmd::run("qemu-img", &["resize", &d.path, &format!("{}G", d.size_gb)]).await?;
                }
            }
        }
    }
    prepare_disks(&st, &mut c).await?;
    ensure_networks(&c).await;
    define(&st, &c).await?;
    save_cfg(&st, &c, false)?;
    Ok(Json(json!({ "ok": true, "applied_on_next_boot": running })))
}

#[derive(Deserialize)]
struct DelQ {
    #[serde(default)]
    disks: bool,
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Query(q): Query<DelQ>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let _ = virsh(&["destroy", &name]).await;
    for s in snapshot_list(&name).await {
        if let Some(n) = s["name"].as_str() {
            let _ = virsh(&["snapshot-delete", &name, n, "--metadata"]).await;
        }
    }
    let mut args = vec!["undefine", name.as_str(), "--nvram", "--managed-save", "--checkpoints-metadata"];
    if virsh_try(&args).await.0 != 0 {
        args = vec!["undefine", name.as_str(), "--nvram"];
        virsh(&args).await?;
    }
    if q.disks {
        if let Some(c) = load_cfg(&st, &name)? {
            for d in c.disks.iter().filter(|d| !d.passthrough) {
                let _ = std::fs::remove_file(&d.path);
            }
        }
        let _ = std::fs::remove_dir(format!("{}/{}", st.cfg.vm_dir, name));
    }
    st.db().execute("DELETE FROM vms WHERE name=?1", [&name])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Action {
    action: String,
}

/// VM arrêtées volontairement (bouton, API) : la surveillance « toujours allumée » ne les relance pas.
fn user_stopped() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

fn all_cfgs(st: &AppState) -> Vec<VmConfig> {
    let db = st.db();
    let Ok(mut s) = db.prepare("SELECT config FROM vms") else { return vec![] };
    let it = s.query_map([], |r| r.get::<_, String>(0)).map(|it| it.filter_map(|x| x.ok()).filter_map(|x| serde_json::from_str(&x).ok()).collect()).unwrap_or_default();
    it
}

/// Au démarrage du NAS : VM avec ordre / délai, puis surveillance des VM « toujours allumées ».
pub fn spawn_supervisor(st: AppState) {
    tokio::spawn(async move {
        if st.cfg.dev_mode {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        let mut v: Vec<VmConfig> = all_cfgs(&st).into_iter().filter(|c| c.autostart && (c.autostart_order > 0 || c.autostart_delay > 0)).collect();
        v.sort_by_key(|c| c.autostart_order);
        for c in v {
            if c.autostart_delay > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(c.autostart_delay.min(3600) as u64)).await;
            }
            if state_of(&c.name).await != "running" {
                match virsh(&["start", &c.name]).await {
                    Ok(_) => tracing::info!("VM {} démarrée (ordre {})", c.name, c.autostart_order),
                    Err(e) => tracing::warn!("VM {} : démarrage impossible : {e:#}", c.name),
                }
            }
        }
        let mut fails: std::collections::HashMap<String, u32> = Default::default();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            for c in all_cfgs(&st).into_iter().filter(|c| c.keep_running) {
                if user_stopped().lock().unwrap().contains(&c.name) {
                    continue;
                }
                let s = state_of(&c.name).await;
                if s == "shut off" || s == "crashed" {
                    let n = fails.entry(c.name.clone()).or_default();
                    *n += 1;
                    // pas de boucle infinie si la VM ne peut pas démarrer
                    if *n > 5 {
                        continue;
                    }
                    tracing::warn!("VM {} arrêtée sans demande : redémarrage ({}/5)", c.name, n);
                    if virsh(&["start", &c.name]).await.is_ok() {
                        crate::jobs::notify(&st, "vm", &format!("La VM « {} » s'était arrêtée : elle a été relancée.", c.name));
                    }
                } else if s == "running" {
                    fails.remove(&c.name);
                }
            }
        }
    });
}

async fn action(_a: AdminUser, Path(name): Path<String>, Json(a): Json<Action>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    match a.action.as_str() {
        "start" | "resume" | "reboot" | "reset" => { user_stopped().lock().unwrap().remove(&name); }
        "shutdown" | "poweroff" | "save" | "pause" => { user_stopped().lock().unwrap().insert(name.clone()); }
        _ => {}
    }
    let cmdname = match a.action.as_str() {
        "start" => "start",
        "shutdown" => "shutdown",
        "poweroff" => "destroy",
        "reboot" => "reboot",
        "reset" => "reset",
        "pause" => "suspend",
        "resume" => "resume",
        "save" => "managedsave",
        _ => return Err(ApiError::bad("action inconnue")),
    };
    if cmdname == "start" {
        check_memory(&name, vm_memory_mb(&name).await)?;
    }
    virsh(&[cmdname, &name]).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Media {
    /// index du lecteur CD dans la config
    index: Option<usize>,
    iso: Option<String>,
}

async fn change_media(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(m): Json<Media>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let mut c = load_cfg(&st, &name)?.ok_or_else(|| ApiError::bad("VM non gérée par nasbyoni"))?;
    let i = m.index.unwrap_or(0);
    if c.cdroms.len() <= i {
        return Err(ApiError::bad("lecteur CD inexistant"));
    }
    if let Some(iso) = &m.iso {
        crate::iso::check_iso_path(&st, iso)?;
    }
    c.cdroms[i].iso = m.iso.clone();
    // nom cible du lecteur dans le XML
    let xml = virsh(&["dumpxml", &name]).await?;
    let targets: Vec<String> = xml
        .split("device='cdrom'")
        .skip(1)
        .filter_map(|blk| blk.split("<target dev='").nth(1).and_then(|r| r.split('\'').next()).map(String::from))
        .collect();
    if state_of(&name).await == "running" {
        if let Some(t) = targets.get(i) {
            match &m.iso {
                Some(iso) => virsh(&["change-media", &name, t, iso, "--live", "--config", "--force"]).await?,
                None => virsh(&["change-media", &name, t, "--eject", "--live", "--config", "--force"]).await?,
            };
        }
    } else {
        define(&st, &c).await?;
    }
    save_cfg(&st, &c, false)?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- instantanés

async fn snapshot_list(name: &str) -> Vec<Value> {
    let out = virsh(&["snapshot-list", name, "--tree"]).await.unwrap_or_default();
    let names = virsh(&["snapshot-list", name, "--name"]).await.unwrap_or_default();
    let current = virsh(&["snapshot-current", name, "--name"]).await.unwrap_or_default();
    let mut v = vec![];
    for n in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let info = virsh(&["snapshot-info", name, n]).await.unwrap_or_default();
        let get = |k: &str| info.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_once(':')).map(|x| x.1.trim().to_string()).unwrap_or_default();
        let xml = virsh(&["snapshot-dumpxml", name, n]).await.unwrap_or_default();
        let desc = xml.split("<description>").nth(1).and_then(|r| r.split("</description>").next()).unwrap_or("").to_string();
        let created = xml.split("<creationTime>").nth(1).and_then(|r| r.split("</creationTime>").next()).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        v.push(json!({
            "name": n, "state": get("State"), "parent": get("Parent"), "current": current.trim() == n,
            "description": desc, "created": created,
        }));
    }
    let _ = out;
    v
}

#[derive(Deserialize)]
struct NewSnap {
    name: String,
    #[serde(default)]
    description: String,
}

async fn snap_create(_a: AdminUser, Path(name): Path<String>, Json(s): Json<NewSnap>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let sn = safe_name(&s.name)?;
    let desc = s.description.replace('\n', " ");
    let r = virsh(&["snapshot-create-as", &name, "--name", &sn, "--description", &desc, "--atomic"]).await;
    if let Err(e) = r {
        let msg = e.to_string();
        if msg.contains("pflash") || msg.contains("nvram") {
            return Err(ApiError::bad(
                "Instantané impossible avec ce micrologiciel UEFI. Éteignez la VM et réessayez, ou utilisez le BIOS classique.",
            ));
        }
        return Err(ApiError::bad(msg));
    }
    Ok(Json(json!({ "ok": true })))
}

async fn snap_revert(_a: AdminUser, Path((name, snap)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let snap = safe_name(&snap)?;
    virsh(&["snapshot-revert", &name, &snap, "--force"]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn snap_delete(_a: AdminUser, Path((name, snap)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let snap = safe_name(&snap)?;
    virsh(&["snapshot-delete", &name, &snap]).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- clonage / import / export

#[derive(Deserialize)]
struct CloneReq {
    new_name: String,
    #[serde(default)]
    linked: bool,
}

async fn clone_vm(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<CloneReq>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let new = safe_name(&r.new_name)?;
    let mut c = load_cfg(&st, &name)?.ok_or_else(|| ApiError::bad("VM non gérée par nasbyoni"))?;
    if state_of(&name).await == "running" {
        return Err(ApiError::bad("éteignez la VM avant de la cloner"));
    }
    let st2 = st.clone();
    let linked = r.linked;
    let job = st.jobs.spawn("vm", &format!("Clonage de {name} → {new}"), move |jobs, jid| async move {
        let dir = format!("{}/{}", st2.cfg.vm_dir, new);
        std::fs::create_dir_all(&dir)?;
        let total = c.disks.len().max(1) as f32;
        for (i, d) in c.disks.iter_mut().enumerate() {
            if d.passthrough { continue; }
            jobs.progress(&jid, 100.0 * i as f32 / total, &format!("copie du disque {}", i + 1));
            let dst = format!("{dir}/disk{i}.qcow2");
            if linked {
                cmd::run("qemu-img", &["create", "-f", "qcow2", "-F", &d.format, "-b", &d.path, &dst]).await?;
            } else {
                cmd::run("qemu-img", &["convert", "-p", "-O", "qcow2", &d.path, &dst]).await?;
            }
            d.path = dst;
            d.format = "qcow2".into();
        }
        c.name = new.clone();
        c.uuid = String::new();
        for n in c.nics.iter_mut() { n.mac = String::new(); }
        c.normalize();
        define(&st2, &c).await?;
        save_cfg(&st2, &c, false).map_err(|e| anyhow::anyhow!(e.message))?;
        Ok(format!("{new} créée"))
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct ImportReq {
    /// fichier .vdi .vmdk .vhd .vhdx .qcow2 .img .raw ou .ova
    source: String,
    config: VmConfig,
}

async fn import(_a: AdminUser, State(st): State<AppState>, Json(r): Json<ImportReq>) -> ApiResult<Json<Value>> {
    let src = crate::files::check_path(&st, &r.source, true)?;
    let mut c = r.config;
    c.name = safe_name(&c.name)?;
    let st2 = st.clone();
    let job = st.jobs.spawn("vm", &format!("Import de {}", c.name), move |jobs, jid| async move {
        let dir = format!("{}/{}", st2.cfg.vm_dir, c.name);
        std::fs::create_dir_all(&dir)?;
        let s = src.to_string_lossy().to_string();
        let mut images = vec![];
        if s.to_lowercase().ends_with(".ova") {
            jobs.progress(&jid, 5.0, "extraction de l'OVA");
            let ex = format!("{dir}/.ova");
            std::fs::create_dir_all(&ex)?;
            cmd::run("tar", &["-xf", &s, "-C", &ex]).await?;
            for e in std::fs::read_dir(&ex)?.flatten() {
                let p = e.path().to_string_lossy().to_string();
                if p.to_lowercase().ends_with(".vmdk") || p.to_lowercase().ends_with(".vdi") { images.push(p); }
            }
            images.sort();
        } else {
            images.push(s.clone());
        }
        if images.is_empty() { anyhow::bail!("aucun disque trouvé dans l'archive"); }
        c.disks.clear();
        for (i, img) in images.iter().enumerate() {
            jobs.progress(&jid, 10.0 + 80.0 * i as f32 / images.len() as f32, &format!("conversion du disque {}", i + 1));
            let dst = format!("{dir}/disk{i}.qcow2");
            cmd::run("qemu-img", &["convert", "-p", "-O", "qcow2", img, &dst]).await?;
            c.disks.push(VmDisk {
                path: dst, size_gb: 0, format: "qcow2".into(), bus: if c.os_type == "windows" { "sata".into() } else { "virtio".into() },
                cache: "writeback".into(), boot_order: if i == 0 { Some(1) } else { None }, discard: true, passthrough: false,
            });
        }
        let _ = std::fs::remove_dir_all(format!("{dir}/.ova"));
        c.normalize();
        ensure_networks(&c).await;
        define(&st2, &c).await?;
        save_cfg(&st2, &c, false).map_err(|e| anyhow::anyhow!(e.message))?;
        Ok(format!("{} importée", c.name))
    });
    Ok(Json(json!({ "job": job })))
}

async fn export(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let c = load_cfg(&st, &name)?.ok_or_else(|| ApiError::bad("VM non gérée par nasbyoni"))?;
    let st2 = st.clone();
    let job = st.jobs.spawn("vm", &format!("Export de {name}"), move |jobs, jid| async move {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M");
        let dir = format!("{}/Backups/VMs/{}-{}", st2.cfg.data_root, c.name, stamp);
        std::fs::create_dir_all(&dir)?;
        for (i, d) in c.disks.iter().enumerate().filter(|(_, d)| !d.passthrough) {
            jobs.progress(&jid, 100.0 * i as f32 / c.disks.len().max(1) as f32, &format!("disque {}", i + 1));
            cmd::run("qemu-img", &["convert", "-U", "-c", "-O", "qcow2", &d.path, &format!("{dir}/disk{i}.qcow2")]).await?;
        }
        std::fs::write(format!("{dir}/vm.json"), serde_json::to_string_pretty(&c)?)?;
        std::fs::write(format!("{dir}/domain.xml"), c.to_xml())?;
        Ok(format!("Exportée dans {dir}"))
    });
    Ok(Json(json!({ "job": job })))
}

// ---------------------------------------------------------------- XML brut (mode expert)

#[derive(Deserialize)]
struct XmlBody {
    xml: String,
}

async fn put_xml(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(b): Json<XmlBody>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    if !b.xml.contains(&format!("<name>{}</name>", esc(&name))) {
        return Err(ApiError::bad("le XML doit garder le même <name>"));
    }
    let f = format!("{}/.{}.xml", st.cfg.vm_dir, name);
    std::fs::write(&f, &b.xml)?;
    let r = virsh(&["define", &f]).await;
    let _ = std::fs::remove_file(&f);
    r?;
    st.db().execute("UPDATE vms SET raw_xml=1 WHERE name=?1", [&name])?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- matériel de l'hôte

async fn host_usb(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("lsusb", &[]).await.unwrap_or_default();
    let mut v = vec![];
    for l in out.lines() {
        // Bus 001 Device 003: ID 046d:c52b Logitech, Inc. Unifying Receiver
        if let Some(rest) = l.split("ID ").nth(1) {
            let (ids, label) = rest.split_once(' ').unwrap_or((rest, ""));
            if let Some((vendor, product)) = ids.split_once(':') {
                if label.contains("root hub") { continue; }
                v.push(json!({ "vendor": vendor, "product": product, "label": label.trim() }));
            }
        }
    }
    Ok(Json(v))
}

async fn host_pci(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let out = cmd::run("lspci", &["-Dnn"]).await.unwrap_or_default();
    let mut v = vec![];
    for l in out.lines() {
        let Some((addr, rest)) = l.split_once(' ') else { continue };
        let group = std::fs::read_link(format!("/sys/bus/pci/devices/{addr}/iommu_group"))
            .ok()
            .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()));
        let driver = std::fs::read_link(format!("/sys/bus/pci/devices/{addr}/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()));
        let class = rest.split(':').next().unwrap_or("").to_string();
        let gpu = class.contains("VGA") || class.contains("3D") || class.contains("Display");
        v.push(json!({ "address": addr, "label": rest, "iommu_group": group, "driver": driver, "gpu": gpu }));
    }
    Ok(Json(v))
}

async fn host_caps(_a: AdminUser) -> ApiResult<Json<Value>> {
    let ovmf = std::path::Path::new("/usr/share/OVMF/OVMF_CODE_4M.fd").exists() || std::path::Path::new("/usr/share/OVMF/OVMF_CODE.fd").exists();
    let swtpm = cmd::which("swtpm");
    let kvm = std::path::Path::new("/dev/kvm").exists();
    let iommu = std::fs::read_dir("/sys/kernel/iommu_groups").map(|d| d.count() > 0).unwrap_or(false);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    Ok(Json(json!({ "uefi": ovmf, "tpm": swtpm, "kvm": kvm, "iommu": iommu, "host_threads": threads })))
}

// ---------------------------------------------------------------- réseaux virtuels (façon VirtualBox)

async fn networks(_a: AdminUser) -> ApiResult<Json<Vec<Value>>> {
    let names = virsh(&["net-list", "--all", "--name"]).await.unwrap_or_default();
    let mut v = vec![];
    for n in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
        let xml = virsh(&["net-dumpxml", n]).await.unwrap_or_default();
        let info = virsh(&["net-info", n]).await.unwrap_or_default();
        let active = info.lines().any(|l| l.starts_with("Active:") && l.contains("yes"));
        let autostart = info.lines().any(|l| l.starts_with("Autostart:") && l.contains("yes"));
        let mode = if xml.contains("<forward mode='nat'") || xml.contains("<forward mode=\"nat\"") || xml.contains("<forward/>") {
            "nat"
        } else if xml.contains("<ip ") {
            "hostonly"
        } else {
            "internal"
        };
        let attr = |tag: &str, a: &str| -> String {
            xml.split(&format!("<{tag} ")).nth(1).and_then(|r| r.split(&format!("{a}='")).nth(1)).and_then(|r| r.split('\'').next()).unwrap_or("").to_string()
        };
        let hosts: Vec<Value> = xml
            .split("<host ")
            .skip(1)
            .map(|h| {
                let g = |a: &str| h.split(&format!("{a}='")).nth(1).and_then(|r| r.split('\'').next()).unwrap_or("").to_string();
                json!({ "mac": g("mac"), "name": g("name"), "ip": g("ip") })
            })
            .collect();
        v.push(json!({
            "name": n, "mode": mode, "active": active, "autostart": autostart,
            "address": attr("ip", "address"), "netmask": attr("ip", "netmask"),
            "dhcp_start": attr("range", "start"), "dhcp_end": attr("range", "end"),
            "bridge": attr("bridge", "name"), "reservations": hosts,
        }));
    }
    for b in crate::network::host_bridges() {
        let ports = crate::network::bridge_ports(&b);
        v.push(json!({ "name": b, "mode": "bridged", "active": true, "autostart": true, "bridge": b,
            "note": if ports.is_empty() { "pont (aucune carte branchée)".to_string() } else { format!("pont vers le réseau local via {}", ports.join(", ")) } }));
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct NewNet {
    name: String,
    mode: String, // nat | hostonly | internal
    /// adresse de l'hôte, ex 192.168.60.1
    #[serde(default)]
    address: String,
    #[serde(default)]
    prefix: u8,
    #[serde(default = "yes")]
    dhcp: bool,
}
fn yes() -> bool { true }

async fn create_network(_a: AdminUser, State(st): State<AppState>, Json(n): Json<NewNet>) -> ApiResult<Json<Value>> {
    let name = safe_name(&n.name)?;
    let mut xml = format!("<network>\n  <name>{name}</name>\n");
    if n.mode == "nat" {
        xml += "  <forward mode='nat'><nat><port start='1024' end='65535'/></nat></forward>\n";
    }
    if n.mode == "nat" || n.mode == "hostonly" {
        let ip: Ipv4Addr = n.address.parse().map_err(|_| ApiError::bad("adresse IPv4 invalide (ex 192.168.60.1)"))?;
        let prefix = if n.prefix == 0 { 24 } else { n.prefix.min(30) };
        let mask = Ipv4Addr::from(u32::MAX << (32 - prefix as u32));
        let base = u32::from(ip) & u32::from(mask);
        xml += &format!("  <ip address='{ip}' netmask='{mask}'>\n");
        if n.dhcp {
            let start = Ipv4Addr::from(base + 100);
            let end = Ipv4Addr::from((base | !u32::from(mask)) - 1);
            xml += &format!("    <dhcp>\n      <range start='{start}' end='{end}'/>\n    </dhcp>\n");
        }
        xml += "  </ip>\n";
    } else if n.mode != "internal" {
        return Err(ApiError::bad("mode inconnu"));
    }
    xml += "</network>\n";
    let f = format!("{}/.net-{name}.xml", st.cfg.vm_dir);
    std::fs::write(&f, xml)?;
    let r = virsh(&["net-define", &f]).await;
    let _ = std::fs::remove_file(&f);
    r?;
    virsh(&["net-start", &name]).await?;
    virsh(&["net-autostart", &name]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_network(_a: AdminUser, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let _ = virsh(&["net-destroy", &name]).await;
    virsh(&["net-undefine", &name]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn net_leases(_a: AdminUser, Path(name): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    let name = safe_name(&name)?;
    let out = virsh(&["net-dhcp-leases", &name]).await.unwrap_or_default();
    let mut v = vec![];
    for l in out.lines().skip(2) {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() >= 5 {
            v.push(json!({ "expiry": format!("{} {}", c[0], c[1]), "mac": c[2], "ip": c[4], "hostname": c.get(5).unwrap_or(&"") }));
        }
    }
    Ok(Json(v))
}

// ---------------------------------------------------------------- changer l'IP d'une VM

#[derive(Deserialize)]
struct SetIp {
    nic: usize,
    /// "dhcp" (IP automatique), "reserve" (IP fixe via le DHCP du NAS), "static" (configurée dans l'invité)
    method: String,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    prefix: u8,
    #[serde(default)]
    gateway: String,
    #[serde(default)]
    dns: String,
}

fn agent_exec_json(path: &str, args: &[String]) -> String {
    json!({ "execute": "guest-exec", "arguments": { "path": path, "arg": args, "capture-output": true } }).to_string()
}

async fn guest_exec(name: &str, path: &str, args: &[String]) -> anyhow::Result<String> {
    let out = virsh(&["qemu-agent-command", name, &agent_exec_json(path, args), "--timeout", "10"]).await?;
    let v: Value = serde_json::from_str(&out)?;
    let pid = v["return"]["pid"].as_i64().ok_or_else(|| anyhow::anyhow!("l'agent invité n'a pas répondu"))?;
    for _ in 0..30 {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        let q = json!({ "execute": "guest-exec-status", "arguments": { "pid": pid } }).to_string();
        let s: Value = serde_json::from_str(&virsh(&["qemu-agent-command", name, &q]).await?)?;
        if s["return"]["exited"].as_bool() == Some(true) {
            use base64::Engine;
            let dec = |k: &str| s["return"][k].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok()).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
            let code = s["return"]["exitcode"].as_i64().unwrap_or(0);
            if code != 0 {
                anyhow::bail!("échec dans la VM (code {code}) : {}{}", dec("out-data"), dec("err-data"));
            }
            return Ok(dec("out-data"));
        }
    }
    anyhow::bail!("délai dépassé en attendant la VM")
}

async fn set_ip(_a: AdminUser, State(st): State<AppState>, Path(name): Path<String>, Json(r): Json<SetIp>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let c = load_cfg(&st, &name)?.ok_or_else(|| ApiError::bad("VM non gérée par nasbyoni"))?;
    let nic = c.nics.get(r.nic).ok_or_else(|| ApiError::bad("carte réseau inexistante"))?.clone();
    let ip: Option<Ipv4Addr> = if r.method == "dhcp" { None } else { Some(r.ip.parse().map_err(|_| ApiError::bad("adresse IP invalide"))?) };
    match r.method.as_str() {
        "reserve" => {
            if nic.mode == "bridged" || nic.mode == "internal" {
                return Err(ApiError::bad("la réservation DHCP n'existe que sur les réseaux NAT / privé hôte du NAS ; utilisez « IP fixe dans la VM »"));
            }
            let _ = virsh(&["net-update", &nic.network, "delete", "ip-dhcp-host", &format!("<host mac='{}'/>", nic.mac), "--live", "--config"]).await;
            let host = format!("<host mac='{}' name='{}' ip='{}'/>", nic.mac, esc(&name), ip.unwrap());
            virsh(&["net-update", &nic.network, "add-last", "ip-dhcp-host", &host, "--live", "--config"]).await?;
            // on demande un renouvellement si l'agent est là (sinon effectif au prochain démarrage)
            let renewed = guest_exec(&name, "/bin/sh", &["-c".into(), "(dhclient -r && dhclient) 2>/dev/null || nmcli networking off && nmcli networking on || networkctl renew all".into()]).await.is_ok();
            Ok(Json(json!({ "ok": true, "message": if renewed { "IP réservée et bail DHCP renouvelé." } else { "IP réservée : elle sera appliquée au prochain renouvellement DHCP (redémarrez la VM)." } })))
        }
        "static" | "dhcp" => {
            let os: Value = virsh(&["qemu-agent-command", &name, "{\"execute\":\"guest-get-osinfo\"}"]).await
                .ok().and_then(|s| serde_json::from_str(&s).ok())
                .ok_or_else(|| ApiError::bad("l'agent invité QEMU n'est pas installé/actif dans la VM (paquet qemu-guest-agent, ou virtio-win sous Windows)"))?;
            let windows = os["return"]["id"].as_str() == Some("mswindows");
            let prefix = if r.prefix == 0 { 24 } else { r.prefix.min(32) };
            for x in [&r.gateway, &r.dns] {
                for part in x.split([',', ' ']).filter(|p| !p.is_empty()) {
                    part.parse::<Ipv4Addr>().map_err(|_| ApiError::bad(format!("adresse invalide : {part}")))?;
                }
            }
            let dns: Vec<&str> = r.dns.split([',', ' ']).filter(|p| !p.is_empty()).collect();
            if windows {
                let mac = nic.mac.replace(':', "-").to_uppercase();
                let script = if r.method == "dhcp" {
                    format!("$a=Get-NetAdapter | ? {{$_.MacAddress -eq '{mac}'}}; Set-NetIPInterface -InterfaceIndex $a.ifIndex -Dhcp Enabled; Set-DnsClientServerAddress -InterfaceIndex $a.ifIndex -ResetServerAddresses; ipconfig /renew | Out-Null")
                } else {
                    let gw = if r.gateway.is_empty() { String::new() } else { format!(" -DefaultGateway {}", r.gateway) };
                    let d = if dns.is_empty() { String::new() } else { format!("; Set-DnsClientServerAddress -InterfaceIndex $a.ifIndex -ServerAddresses {}", dns.join(",")) };
                    format!("$a=Get-NetAdapter | ? {{$_.MacAddress -eq '{mac}'}}; Remove-NetIPAddress -InterfaceIndex $a.ifIndex -AddressFamily IPv4 -Confirm:$false -EA SilentlyContinue; Remove-NetRoute -InterfaceIndex $a.ifIndex -DestinationPrefix 0.0.0.0/0 -Confirm:$false -EA SilentlyContinue; New-NetIPAddress -InterfaceIndex $a.ifIndex -IPAddress {} -PrefixLength {prefix}{gw} | Out-Null{d}", ip.unwrap())
                };
                guest_exec(&name, "powershell.exe", &["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script]).await?;
            } else {
                let mac = nic.mac.to_lowercase();
                let ipcidr = ip.map(|i| format!("{i}/{prefix}")).unwrap_or_default();
                let gw = r.gateway.clone();
                let dns_s = dns.join(" ");
                let script = format!(r#"
set -e
IF=$(for i in /sys/class/net/*; do [ "$(cat $i/address)" = "{mac}" ] && basename $i; done | head -n1)
[ -n "$IF" ] || {{ echo "interface {mac} introuvable"; exit 3; }}
METHOD="{method}"
if command -v nmcli >/dev/null 2>&1 && nmcli -t general status >/dev/null 2>&1; then
  CON=$(nmcli -t -f NAME,DEVICE con show | awk -F: -v d="$IF" '$2==d{{print $1; exit}}')
  [ -n "$CON" ] || {{ nmcli con add type ethernet ifname "$IF" con-name "$IF"; CON="$IF"; }}
  if [ "$METHOD" = dhcp ]; then nmcli con mod "$CON" ipv4.method auto ipv4.addresses "" ipv4.gateway "" ipv4.dns "";
  else nmcli con mod "$CON" ipv4.method manual ipv4.addresses "{ipcidr}" ipv4.gateway "{gw}" ipv4.dns "{dns_s}"; fi
  nmcli con up "$CON" >/dev/null 2>&1 &
elif command -v netplan >/dev/null 2>&1; then
  F=/etc/netplan/99-nasbyoni-$IF.yaml
  if [ "$METHOD" = dhcp ]; then printf 'network:\n  version: 2\n  ethernets:\n    %s:\n      dhcp4: true\n' "$IF" > $F
  else printf 'network:\n  version: 2\n  ethernets:\n    %s:\n      dhcp4: false\n      addresses: [%s]\n%s%s' "$IF" "{ipcidr}" "$( [ -n "{gw}" ] && printf '      routes:\n        - to: default\n          via: %s\n' "{gw}")" "$( [ -n "{dns_s}" ] && printf '      nameservers:\n        addresses: [%s]\n' "$(echo {dns_s} | tr ' ' ',')")" > $F; fi
  chmod 600 $F; (netplan apply >/dev/null 2>&1 &)
elif [ -f /etc/network/interfaces ]; then
  mkdir -p /etc/network/interfaces.d
  sed -i "/^\(auto\|allow-hotplug\|iface\) $IF/d" /etc/network/interfaces
  if [ "$METHOD" = dhcp ]; then printf 'auto %s\niface %s inet dhcp\n' "$IF" "$IF" > /etc/network/interfaces.d/$IF
  else printf 'auto %s\niface %s inet static\n  address %s\n%s%s' "$IF" "$IF" "{ipcidr}" "$( [ -n "{gw}" ] && echo "  gateway {gw}")
" "$( [ -n "{dns_s}" ] && echo "  dns-nameservers {dns_s}")
" > /etc/network/interfaces.d/$IF; fi
  (ifdown $IF; ifup $IF) >/dev/null 2>&1 &
else
  ip addr flush dev $IF
  if [ "$METHOD" != dhcp ]; then ip addr add {ipcidr} dev $IF; [ -n "{gw}" ] && ip route replace default via {gw}; fi
fi
echo ok
"#, method = r.method);
                guest_exec(&name, "/bin/sh", &["-c".into(), script]).await?;
            }
            Ok(Json(json!({ "ok": true, "message": "Configuration réseau appliquée dans la VM." })))
        }
        _ => Err(ApiError::bad("méthode inconnue")),
    }
}

async fn free_reservation(_a: AdminUser, Path((net, mac)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let net = safe_name(&net)?;
    if !mac.chars().all(|c| c.is_ascii_hexdigit() || c == ':') {
        return Err(ApiError::bad("MAC invalide"));
    }
    virsh(&["net-update", &net, "delete", "ip-dhcp-host", &format!("<host mac='{mac}'/>"), "--live", "--config"]).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Resize {
    size_gb: u64,
}

/// Agrandit un disque virtuel (à chaud si la VM tourne). Réduire n'est pas proposé : cela détruit des données.
async fn resize_disk(_a: AdminUser, State(st): State<AppState>, Path((name, idx)): Path<(String, usize)>, Json(r): Json<Resize>) -> ApiResult<Json<Value>> {
    let name = safe_name(&name)?;
    let mut c = load_cfg(&st, &name)?.ok_or_else(|| ApiError::not_found("VM introuvable"))?;
    let d = c.disks.get(idx).cloned().ok_or_else(|| ApiError::not_found("disque introuvable"))?;
    if d.passthrough {
        return Err(ApiError::bad("disque physique : sa taille ne se change pas"));
    }
    let info = cmd::run("qemu-img", &["info", "-U", "--output=json", &d.path]).await?;
    let cur = serde_json::from_str::<Value>(&info).ok().and_then(|v| v["virtual-size"].as_u64()).unwrap_or(0);
    let want = r.size_gb * 1024 * 1024 * 1024;
    if want <= cur {
        return Err(ApiError::bad(format!("la nouvelle taille doit dépasser la taille actuelle ({} Go)", cur / 1024 / 1024 / 1024)));
    }
    if r.size_gb > 65536 {
        return Err(ApiError::bad("taille trop grande"));
    }
    let running = state_of(&name).await == "running";
    if running {
        // cible du disque dans la VM (vda, sdb…)
        let bl = virsh(&["domblklist", &name]).await?;
        let target = bl.lines().find(|l| l.split_whitespace().nth(1) == Some(d.path.as_str())).and_then(|l| l.split_whitespace().next())
            .ok_or_else(|| ApiError::bad("disque introuvable dans la VM en cours"))?.to_string();
        virsh(&["blockresize", &name, &target, &format!("{}G", r.size_gb)]).await?;
    } else {
        cmd::run("qemu-img", &["resize", &d.path, &format!("{}G", r.size_gb)]).await?;
    }
    c.disks[idx].size_gb = r.size_gb;
    save_cfg(&st, &c, false)?;
    let hint = if c.os_type == "windows" {
        "Disque agrandi. Dans Windows : Gestion des disques → clic droit sur C: → Étendre le volume."
    } else {
        "Disque agrandi. Dans la VM : « sudo growpart /dev/vda 1 && sudo resize2fs /dev/vda1 » (les images cloud le font seules au redémarrage)."
    };
    Ok(Json(json!({ "ok": true, "message": hint, "live": running })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/vms", get(list).post(create))
        .route("/vms/host/usb", get(host_usb))
        .route("/vms/host/pci", get(host_pci))
        .route("/vms/host/caps", get(host_caps))
        .route("/vms/import", post(import))
        .route("/vms/networks", get(networks).post(create_network))
        .route("/vms/networks/:name", delete(delete_network))
        .route("/vms/networks/:name/leases", get(net_leases))
        .route("/vms/networks/:name/reservations/:mac", delete(free_reservation))
        .route("/vms/:name", get(get_vm).put(update).delete(remove))
        .route("/vms/:name/action", post(action))
        .route("/vms/:name/media", post(change_media))
        .route("/vms/:name/snapshots", post(snap_create))
        .route("/vms/:name/snapshots/:snap/revert", post(snap_revert))
        .route("/vms/:name/snapshots/:snap", delete(snap_delete))
        .route("/vms/:name/clone", post(clone_vm))
        .route("/vms/:name/export", post(export))
        .route("/vms/:name/xml", put(put_xml))
        .route("/vms/:name/ip", post(set_ip))
        .route("/vms/:name/disks/:idx/resize", post(resize_disk))
}

/// Port VNC local de la VM (pour la console web)
pub async fn vnc_port(name: &str) -> anyhow::Result<u16> {
    let out = virsh(&["vncdisplay", name]).await?;
    let d = out.trim().rsplit(':').next().unwrap_or("0");
    let n: u16 = d.parse().unwrap_or(0);
    Ok(5900 + n)
}

/// Mémoire du NAS en Mo : (totale, disponible maintenant).
pub fn host_memory_mb() -> (u64, u64) {
    let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let get = |k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) / 1024;
    (get("MemTotal:"), get("MemAvailable:"))
}

/// Refuse clairement une VM qui demande plus de mémoire que le NAS n'en a de libre.
pub fn check_memory(name: &str, mb: u64) -> ApiResult<()> {
    let (total, avail) = host_memory_mb();
    if total == 0 || mb <= avail {
        return Ok(());
    }
    let go = |m: u64| format!("{:.1}", m as f64 / 1024.0);
    Err(ApiError::bad(format!(
        "pas assez de mémoire pour {name} : la VM demande {} Go mais le NAS n'a que {} Go libres (sur {} Go). Réduisez la mémoire de la VM ou arrêtez d'autres VM/applis.",
        go(mb), go(avail), go(total)
    )))
}

/// Mémoire configurée d'une VM (Mo), lue dans libvirt.
pub async fn vm_memory_mb(name: &str) -> u64 {
    let out = virsh(&["dominfo", name]).await.unwrap_or_default();
    out.lines().find(|l| l.starts_with("Max memory")).and_then(|l| l.split_whitespace().nth(2)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) / 1024
}
