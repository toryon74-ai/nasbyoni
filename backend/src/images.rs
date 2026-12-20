//! Images disque et ISO : les monter pour parcourir / modifier leurs fichiers, en créer
//! (depuis un disque, depuis un dossier, ou vides), les convertir, les écrire sur un disque / une clé USB.
//!
//! Montages dans /mnt/images/<nom> (une partition par sous-dossier p1, p2…), visibles dans Fichiers.
//! ISO : boucle en lecture seule. .img / .raw : losetup avec partitions. qcow2 / vmdk / vdi / vhd(x) : qemu-nbd.

use crate::{
    auth::AdminUser,
    cmd, db,
    error::{ApiError, ApiResult},
    jobs::Jobs,
    state::AppState,
};
use axum::{extract::State, routing::{get, post}, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::AsyncReadExt;

const EXTS: &[&str] = &["iso", "img", "raw", "qcow2", "vmdk", "vdi", "vhd", "vhdx"];

#[derive(Serialize, Deserialize, Clone)]
struct Attach {
    name: String,
    file: String,
    /// /dev/loopN, /dev/nbdN ou vide (ISO montée directement)
    dev: String,
    rw: bool,
    mounts: Vec<String>,
}

fn load(st: &AppState) -> Vec<Attach> {
    db::get_setting(&st.db(), "image_mounts").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save(st: &AppState, v: &[Attach]) -> ApiResult<()> {
    db::set_setting(&st.db(), "image_mounts", &serde_json::to_string(v)?)?;
    Ok(())
}

/// (nom, point de montage) des images montées : racines du gestionnaire de fichiers.
pub fn mounted(st: &AppState) -> Vec<(String, String)> {
    load(st).into_iter().filter(|a| !a.mounts.is_empty()).map(|a| (a.name.clone(), format!("{}/{}", st.cfg.images_root, a.name))).collect()
}

fn ext_of(p: &str) -> String {
    FsPath::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn mount_points() -> Vec<String> {
    std::fs::read_to_string("/proc/mounts").unwrap_or_default().lines().filter_map(|l| l.split_whitespace().nth(1).map(String::from)).collect()
}

/// Une image utilisée par une VM allumée ne doit jamais être montée en écriture (corruption assurée).
async fn used_by_running_vm(file: &str) -> Option<String> {
    let list = crate::vm::virsh(&["list", "--name", "--state-running"]).await.unwrap_or_default();
    for vm in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if crate::vm::virsh(&["domblklist", vm]).await.unwrap_or_default().lines().any(|l| l.split_whitespace().nth(1) == Some(file)) {
            return Some(vm.to_string());
        }
    }
    None
}

fn partitions(dev: &str) -> Vec<String> {
    let base = dev.trim_start_matches("/dev/");
    let mut v: Vec<String> = std::fs::read_dir(format!("/sys/block/{base}"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with(base) && n.len() > base.len()).collect())
        .unwrap_or_default();
    v.sort_by_key(|n| n.trim_start_matches(base).trim_start_matches('p').parse::<u32>().unwrap_or(0));
    v.into_iter().map(|n| format!("/dev/{n}")).collect()
}

async fn free_nbd() -> anyhow::Result<String> {
    let _ = cmd::run("modprobe", &["nbd", "max_part=16"]).await;
    for i in 0..16 {
        let size = std::fs::read_to_string(format!("/sys/block/nbd{i}/size")).unwrap_or_default();
        if size.trim() == "0" && !FsPath::new(&format!("/sys/block/nbd{i}/pid")).exists() {
            return Ok(format!("/dev/nbd{i}"));
        }
    }
    anyhow::bail!("plus de périphérique nbd libre (démontez une image)")
}

#[derive(Deserialize)]
struct MountReq {
    path: String,
    #[serde(default)]
    rw: bool,
}

async fn mount(_a: AdminUser, State(st): State<AppState>, Json(r): Json<MountReq>) -> ApiResult<Json<Value>> {
    let file = crate::files::check_path(&st, &r.path, true)?;
    if !file.is_file() {
        return Err(ApiError::bad("fichier introuvable"));
    }
    let fs = file.to_string_lossy().to_string();
    let ext = ext_of(&fs);
    if !EXTS.contains(&ext.as_str()) {
        return Err(ApiError::bad("format non pris en charge (iso, img, raw, qcow2, vmdk, vdi, vhd, vhdx)"));
    }
    let mut all = load(&st);
    if all.iter().any(|a| a.file == fs) {
        return Err(ApiError::bad("cette image est déjà montée"));
    }
    let rw = r.rw && ext != "iso";
    if let Some(vm) = used_by_running_vm(&fs).await {
        if rw {
            return Err(ApiError::bad(format!("la VM « {vm} » utilise ce disque : éteignez-la ou montez en lecture seule")));
        }
    }
    // nom du dossier : celui du fichier, sans doublon
    let stem: String = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
        .chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    let mut name = if stem.is_empty() { "image".to_string() } else { stem };
    let mut n = 2;
    while all.iter().any(|a| a.name == name) || FsPath::new(&format!("{}/{name}", st.cfg.images_root)).exists() {
        name = format!("{}-{n}", name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-'));
        n += 1;
    }
    if st.cfg.dev_mode {
        return Err(ApiError::bad("mode développement : montage désactivé"));
    }
    let mp = format!("{}/{name}", st.cfg.images_root);
    std::fs::create_dir_all(&mp)?;
    let ro = if rw { "rw" } else { "ro" };
    let mut a = Attach { name: name.clone(), file: fs.clone(), dev: String::new(), rw, mounts: vec![] };
    let res: anyhow::Result<()> = async {
        if ext == "iso" {
            cmd::run("mount", &["-o", "loop,ro", &fs, &mp]).await?;
            a.mounts.push(mp.clone());
            return Ok(());
        }
        let dev = if ext == "img" || ext == "raw" {
            let mut args = vec!["-f", "--show", "-P"];
            if !rw { args.push("-r"); }
            args.push(&fs);
            cmd::run("losetup", &args).await?.trim().to_string()
        } else {
            let dev = free_nbd().await?;
            let fmt = match ext.as_str() { "vhd" => "vpc", e => e };
            let mut args = vec!["--format", fmt, "--connect", &dev];
            if !rw { args.insert(0, "--read-only"); }
            args.push(&fs);
            cmd::run("qemu-nbd", &args).await?;
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            let _ = cmd::run("partprobe", &[&dev]).await;
            dev
        };
        a.dev = dev.clone();
        let parts = partitions(&dev);
        let targets: Vec<String> = if parts.is_empty() { vec![dev.clone()] } else { parts };
        for (i, p) in targets.iter().enumerate() {
            let sub = if targets.len() == 1 && p == &dev { mp.clone() } else { format!("{mp}/p{}", i + 1) };
            std::fs::create_dir_all(&sub)?;
            // swap, LVM, partitions vides… : on passe à la suivante
            if cmd::try_run("mount", &["-o", ro, p, &sub]).await.0 == 0 {
                a.mounts.push(sub);
            } else {
                let _ = std::fs::remove_dir(&sub);
            }
        }
        if a.mounts.is_empty() {
            anyhow::bail!("aucune partition lisible dans cette image (système de fichiers inconnu, chiffré ou LVM)");
        }
        Ok(())
    }.await;
    if let Err(e) = res {
        detach(&a, &mp).await;
        return Err(ApiError::bad(e.to_string()));
    }
    let count = a.mounts.len();
    all.push(a);
    save(&st, &all)?;
    Ok(Json(json!({ "ok": true, "path": mp, "partitions": count })))
}

async fn detach(a: &Attach, mp: &str) {
    let mut ms: Vec<String> = mount_points().into_iter().filter(|m| m == mp || m.starts_with(&format!("{mp}/"))).collect();
    ms.sort_by_key(|m| std::cmp::Reverse(m.len()));
    for m in ms {
        if cmd::try_run("umount", &[&m]).await.0 != 0 {
            let _ = cmd::try_run("umount", &["-l", &m]).await;
        }
    }
    let _ = cmd::run("sync", &[]).await;
    if a.dev.starts_with("/dev/loop") {
        let _ = cmd::run("losetup", &["-d", &a.dev]).await;
    } else if a.dev.starts_with("/dev/nbd") {
        let _ = cmd::run("qemu-nbd", &["--disconnect", &a.dev]).await;
    }
    if let Ok(rd) = std::fs::read_dir(mp) {
        for e in rd.flatten() {
            let _ = std::fs::remove_dir(e.path());
        }
    }
    let _ = std::fs::remove_dir(mp);
}

#[derive(Deserialize)]
struct NameReq {
    name: String,
}

async fn unmount(_a: AdminUser, State(st): State<AppState>, Json(r): Json<NameReq>) -> ApiResult<Json<Value>> {
    let mut all = load(&st);
    let i = all.iter().position(|a| a.name == r.name).ok_or_else(|| ApiError::not_found("image non montée"))?;
    let a = all.remove(i);
    detach(&a, &format!("{}/{}", st.cfg.images_root, a.name)).await;
    save(&st, &all)?;
    Ok(Json(json!({ "ok": true })))
}

/// Au démarrage : on oublie les montages qui n'existent plus (redémarrage du NAS).
pub fn reset(st: &AppState) {
    let mps = mount_points();
    let keep: Vec<Attach> = load(st).into_iter().filter(|a| a.mounts.iter().any(|m| mps.contains(m))).collect();
    let _ = save(st, &keep);
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mut files = vec![];
    let dirs = [PathBuf::from(&st.cfg.iso_dir), PathBuf::from(&st.cfg.vm_dir).join(".images")];
    for dir in dirs {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path().to_string_lossy().to_string();
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') || !EXTS.contains(&ext_of(&p).as_str()) {
                    continue;
                }
                let md = e.metadata().ok();
                files.push(json!({ "name": n, "path": p, "size": md.map(|m| m.len()).unwrap_or(0), "ext": ext_of(&p) }));
            }
        }
    }
    let mounts: Vec<Value> = load(&st).into_iter().map(|a| json!({
        "name": a.name, "file": a.file, "rw": a.rw, "path": format!("{}/{}", st.cfg.images_root, a.name), "partitions": a.mounts.len(),
    })).collect();
    let disks: Vec<Value> = crate::storage::list_disks(&st).await.unwrap_or_default().into_iter()
        .map(|d| json!({ "name": d.name, "path": d.path, "model": d.model, "size": d.size, "system": d.system, "pool": d.pool, "removable": d.removable, "kind": d.kind }))
        .collect();
    Ok(Json(json!({ "files": files, "mounts": mounts, "disks": disks, "dir": st.cfg.iso_dir })))
}

/// Lance une commande longue et suit sa progression (« (12.34/100%) » de qemu-img, « 12.3% done » de xorriso).
async fn run_progress(jobs: &Jobs, jid: &str, label: &str, prog: &str, args: &[String]) -> anyhow::Result<()> {
    let mut ch = tokio::process::Command::new(prog).args(args).env("LC_ALL", "C")
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()
        .map_err(|e| anyhow::anyhow!("impossible de lancer {prog} : {e}"))?;
    let mut out = ch.stdout.take().unwrap();
    let mut err = ch.stderr.take().unwrap();
    let jobs2 = jobs.clone();
    let jid2 = jid.to_string();
    let label2 = label.to_string();
    let parse = move |txt: &str| -> Option<f32> {
        let i = txt.rfind("/100%").or_else(|| txt.rfind("% done"))?;
        let head = &txt[..i];
        let num: String = head.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().chars().rev().collect();
        num.parse().ok()
    };
    let t_out = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        while let Ok(n) = out.read(&mut buf).await {
            if n == 0 { break; }
            if let Some(p) = parse(&String::from_utf8_lossy(&buf[..n])) {
                jobs2.progress(&jid2, p, &format!("{label2} — {p:.0} %"));
            }
        }
    });
    let mut errtxt = String::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = err.read(&mut buf).await {
        if n == 0 { break; }
        let s = String::from_utf8_lossy(&buf[..n]).to_string();
        if let Some(p) = parse(&s) {
            jobs.progress(jid, p, &format!("{label} — {p:.0} %"));
        }
        errtxt.push_str(&s);
        if errtxt.len() > 8000 { errtxt = errtxt[errtxt.len() - 4000..].to_string(); }
    }
    let _ = t_out.await;
    let st = ch.wait().await?;
    if !st.success() {
        anyhow::bail!("{}", errtxt.lines().filter(|l| !l.contains("% done")).last().unwrap_or("échec"));
    }
    Ok(())
}

fn safe_file_name(n: &str) -> ApiResult<String> {
    let n = n.trim();
    if n.is_empty() || n.len() > 120 || n.starts_with('.') || n.contains('/') || n.contains("..") || n.contains('\0') {
        return Err(ApiError::bad("nom de fichier invalide"));
    }
    Ok(n.to_string())
}

fn qemu_fmt(ext: &str) -> &'static str {
    match ext { "qcow2" => "qcow2", "vmdk" => "vmdk", "vdi" => "vdi", "vhd" => "vpc", "vhdx" => "vhdx", _ => "raw" }
}

#[derive(Deserialize)]
struct CreateReq {
    /// disk (copie d'un disque entier) | folder (ISO d'un dossier) | empty (image vide)
    mode: String,
    #[serde(default)]
    source: String,
    /// nom du fichier créé (avec son extension : .img, .qcow2, .vmdk, .vdi, .vhdx, .iso)
    name: String,
    #[serde(default)]
    size_gb: u64,
    /// dossier de destination (par défaut le dossier des ISO)
    #[serde(default)]
    dest: String,
}

async fn create(_a: AdminUser, State(st): State<AppState>, Json(r): Json<CreateReq>) -> ApiResult<Json<Value>> {
    let name = safe_file_name(&r.name)?;
    let ext = ext_of(&name);
    let dir = if r.dest.is_empty() { PathBuf::from(&st.cfg.iso_dir) } else { crate::files::check_path(&st, &r.dest, true)? };
    let out = dir.join(&name);
    if out.exists() {
        return Err(ApiError::bad("un fichier porte déjà ce nom"));
    }
    let outs = out.to_string_lossy().to_string();
    let (title, prog, args): (String, &str, Vec<String>) = match r.mode.as_str() {
        "disk" => {
            if !["img", "raw", "qcow2", "vmdk", "vdi", "vhd", "vhdx"].contains(&ext.as_str()) {
                return Err(ApiError::bad("extension attendue : .img, .qcow2, .vmdk, .vdi, .vhd ou .vhdx"));
            }
            let d = crate::storage::list_disks(&st).await?.into_iter().find(|d| d.path == r.source).ok_or_else(|| ApiError::bad("disque introuvable"))?;
            if d.system {
                return Err(ApiError::bad("le disque système du NAS ne peut pas être copié pendant qu'il fonctionne"));
            }
            (format!("Image du disque {} → {name}", d.path), "qemu-img",
                vec!["convert".into(), "-p".into(), "-f".into(), "raw".into(), "-O".into(), qemu_fmt(&ext).into(), d.path.clone(), outs.clone()])
        }
        "folder" => {
            if ext != "iso" {
                return Err(ApiError::bad("une image de dossier est une .iso"));
            }
            let src = crate::files::check_path(&st, &r.source, true)?;
            if !src.is_dir() {
                return Err(ApiError::bad("choisissez un dossier"));
            }
            let label: String = src.file_name().map(|s| s.to_string_lossy().to_uppercase()).unwrap_or_default()
                .chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(32).collect();
            (format!("Création de {name} depuis {}", src.display()), "xorriso",
                vec!["-as".into(), "mkisofs".into(), "-J".into(), "-R".into(), "-joliet-long".into(), "-V".into(), if label.is_empty() { "NASBYONI".into() } else { label },
                    "-o".into(), outs.clone(), src.to_string_lossy().into()])
        }
        "empty" => {
            if r.size_gb == 0 || r.size_gb > 65536 {
                return Err(ApiError::bad("taille invalide"));
            }
            if ext == "iso" {
                return Err(ApiError::bad("une ISO vide n'a pas de sens : choisissez .img, .qcow2…"));
            }
            (format!("Image vide {name}"), "qemu-img", vec!["create".into(), "-f".into(), qemu_fmt(&ext).into(), outs.clone(), format!("{}G", r.size_gb)])
        }
        _ => return Err(ApiError::bad("mode inconnu")),
    };
    let job = st.jobs.spawn("iso", &title, move |jobs, jid| async move {
        let r = run_progress(&jobs, &jid, "création", prog, &args).await;
        if r.is_err() {
            let _ = std::fs::remove_file(&outs);
        }
        r?;
        Ok(format!("{outs} créé"))
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct ConvertReq {
    path: String,
    /// qcow2 | img | vmdk | vdi | vhd | vhdx
    format: String,
}

async fn convert(_a: AdminUser, State(st): State<AppState>, Json(r): Json<ConvertReq>) -> ApiResult<Json<Value>> {
    let src = crate::files::check_path(&st, &r.path, true)?;
    if !["qcow2", "img", "vmdk", "vdi", "vhd", "vhdx"].contains(&r.format.as_str()) {
        return Err(ApiError::bad("format inconnu"));
    }
    let out = src.with_extension(&r.format);
    if out.exists() {
        return Err(ApiError::bad(format!("{} existe déjà", out.display())));
    }
    let outs = out.to_string_lossy().to_string();
    let mut args: Vec<String> = vec!["convert".into(), "-p".into()];
    if ext_of(&r.path) == "iso" {
        args.extend(["-f".into(), "raw".into()]);
    }
    args.extend(["-O".into(), qemu_fmt(&r.format).into(), src.to_string_lossy().into(), outs.clone()]);
    let title = format!("Conversion de {} en .{}", src.file_name().unwrap_or_default().to_string_lossy(), r.format);
    let job = st.jobs.spawn("iso", &title, move |jobs, jid| async move {
        let res = run_progress(&jobs, &jid, "conversion", "qemu-img", &args).await;
        if res.is_err() { let _ = std::fs::remove_file(&outs); }
        res?;
        Ok(format!("{outs} créé"))
    });
    Ok(Json(json!({ "job": job })))
}

#[derive(Deserialize)]
struct WriteReq {
    path: String,
    device: String,
    /// nom du disque retapé par l'utilisateur pour confirmer
    confirm: String,
}

/// Écrit une ISO / image sur un disque ou une clé USB (comme Etcher). Le disque est entièrement effacé.
async fn write(_a: AdminUser, State(st): State<AppState>, Json(r): Json<WriteReq>) -> ApiResult<Json<Value>> {
    let src = crate::files::check_path(&st, &r.path, true)?;
    let d = crate::storage::list_disks(&st).await?.into_iter().find(|d| d.path == r.device).ok_or_else(|| ApiError::bad("disque introuvable"))?;
    if d.system || d.pool.is_some() {
        return Err(ApiError::bad("ce disque fait partie du NAS (système ou volume) : impossible d'écrire dessus"));
    }
    if r.confirm.trim() != d.name {
        return Err(ApiError::bad(format!("tapez « {} » pour confirmer l'effacement", d.name)));
    }
    let ss = src.to_string_lossy().to_string();
    let size = std::fs::metadata(&src)?.len();
    let virt = if ext_of(&ss) == "iso" || ext_of(&ss) == "img" || ext_of(&ss) == "raw" { size } else {
        cmd::run("qemu-img", &["info", "--output=json", &ss]).await.ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["virtual-size"].as_u64()).unwrap_or(size)
    };
    if virt > d.size {
        return Err(ApiError::bad("l'image est plus grande que le disque"));
    }
    // démonte d'éventuelles partitions de la clé
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    for l in mounts.lines() {
        let mut it = l.split_whitespace();
        if let (Some(dev), Some(mp)) = (it.next(), it.next()) {
            if dev.starts_with(&d.path) {
                let _ = cmd::run("umount", &[mp]).await;
            }
        }
    }
    let mut args: Vec<String> = vec!["convert".into(), "-p".into(), "-n".into()];
    if ["iso", "img", "raw"].contains(&ext_of(&ss).as_str()) {
        args.extend(["-f".into(), "raw".into()]);
    }
    args.extend(["-O".into(), "raw".into(), ss.clone(), d.path.clone()]);
    let title = format!("Écriture de {} sur {} ({})", src.file_name().unwrap_or_default().to_string_lossy(), d.path, d.model);
    let dev = d.path.clone();
    let job = st.jobs.spawn("iso", &title, move |jobs, jid| async move {
        let _ = cmd::run("wipefs", &["-a", &dev]).await;
        run_progress(&jobs, &jid, "écriture", "qemu-img", &args).await?;
        let _ = cmd::run("sync", &[]).await;
        let _ = cmd::run("partprobe", &[&dev]).await;
        Ok(format!("Image écrite sur {dev} : vous pouvez débrancher le disque"))
    });
    Ok(Json(json!({ "job": job })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/images", get(list))
        .route("/images/mount", post(mount))
        .route("/images/unmount", post(unmount))
        .route("/images/create", post(create))
        .route("/images/convert", post(convert))
        .route("/images/write", post(write))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(safe_file_name("../x.img").is_err());
        assert!(safe_file_name("sauvegarde.qcow2").is_ok());
        assert_eq!(qemu_fmt("vhd"), "vpc");
        assert_eq!(ext_of("/a/b.QCOW2"), "qcow2");
    }
}
