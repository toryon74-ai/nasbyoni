//! Modèles de VM « en 1 clic » : l'installation complète se fait toute seule.
//! Vous choisissez seulement un nom, un identifiant et un mot de passe.
//!
//! - Debian 13 / Ubuntu 24.04 : image cloud officielle + cloud-init (disque de configuration NoCloud).
//! - Windows 11 : votre ISO officielle + fichier de réponses autounattend.xml (compte local, sans
//!   compte Microsoft) + pilotes et agent virtio-win installés à la première ouverture de session.
//! - Linux Mint / Debian / Ubuntu depuis une ISO : ISO complétée d'un fichier de réponses (ubiquity, preseed, autoinstall).
//! - Windows 10 / 11 depuis l'ISO officielle ; « Autre système » : n'importe quelle ISO ou image disque.
//! Sources : téléchargement officiel, fichier du NAS (ISO / .img / .qcow2…) ou adresse URL.

use crate::{
    auth::AdminUser,
    cmd::{self, safe_name},
    error::{ApiError, ApiResult},
    jobs::Jobs,
    state::AppState,
    vm::{define_pub, ensure_networks_pub, load_cfg_pub, prepare_disks_pub, save_cfg_pub, virsh},
    vm_xml::{esc, VmCdrom, VmConfig, VmDisk, VmNic},
};
use axum::{extract::State, routing::{get, post}, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

struct Tpl {
    id: &'static str,
    label: &'static str,
    os: &'static str,
    min_ram: u64,
    ram: u64,
    cores: u32,
    disk: u64,
    min_disk: u64,
    needs_user: bool,
    /// sources possibles : auto (téléchargement officiel), iso, img, url
    sources: &'static [&'static str],
    note: &'static str,
}

const TEMPLATES: &[Tpl] = &[
    Tpl { id: "debian13", label: "Debian 13 « Trixie »", os: "linux", min_ram: 512, ram: 2048, cores: 2, disk: 20, min_disk: 4, needs_user: true,
        sources: &["auto", "iso", "img", "url"],
        note: "Image officielle téléchargée et vérifiée, ou votre ISO / IMG. Installation sans intervention, SSH activé, agent invité installé." },
    Tpl { id: "ubuntu2404", label: "Ubuntu Server 24.04 LTS", os: "linux", min_ram: 1024, ram: 2048, cores: 2, disk: 25, min_disk: 5, needs_user: true,
        sources: &["auto", "iso", "img", "url"],
        note: "Image officielle téléchargée et vérifiée, ou votre ISO / IMG. Installation sans intervention, SSH activé." },
    Tpl { id: "mint", label: "Linux Mint", os: "linux", min_ram: 2048, ram: 4096, cores: 2, disk: 40, min_disk: 20, needs_user: true,
        sources: &["auto", "iso", "url"],
        note: "Dernière version officielle (Cinnamon, Xfce ou MATE) ou votre ISO. Bureau complet installé sans intervention. 10 à 20 minutes." },
    Tpl { id: "win11", label: "Windows 11", os: "windows", min_ram: 4096, ram: 8192, cores: 4, disk: 80, min_disk: 64, needs_user: true,
        sources: &["iso", "url"],
        note: "Depuis votre ISO officielle (microsoft.com). Compte local sans compte Microsoft, pilotes et agent installés. 20 à 40 minutes." },
    Tpl { id: "win10", label: "Windows 10", os: "windows", min_ram: 2048, ram: 4096, cores: 2, disk: 64, min_disk: 32, needs_user: true,
        sources: &["iso", "url"],
        note: "Depuis votre ISO officielle (microsoft.com). Compte local, pilotes et agent installés. 20 à 40 minutes." },
    Tpl { id: "other", label: "Autre système", os: "other", min_ram: 256, ram: 2048, cores: 2, disk: 32, min_disk: 1, needs_user: false,
        sources: &["iso", "img", "url"],
        note: "N'importe quelle ISO (installation dans la console) ou image disque prête à démarrer (.img, .qcow2, .vmdk, .vdi, .raw…)." },
];

const DEBIAN_URL: &str = "https://cloud.debian.org/images/cloud/trixie/latest/debian-13-genericcloud-amd64.qcow2";
const DEBIAN_SUMS: &str = "https://cloud.debian.org/images/cloud/trixie/latest/SHA512SUMS";
const UBUNTU_URL: &str = "https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img";
const UBUNTU_SUMS: &str = "https://cloud-images.ubuntu.com/noble/current/SHA256SUMS";
const VIRTIO_URL: &str = "https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/stable-virtio/virtio-win.iso";
const MINT_MIRROR: &str = "https://mirrors.kernel.org/linuxmint/stable/";

const IMAGE_EXTS: &[&str] = &["iso", "img", "qcow2", "raw", "vmdk", "vdi", "vhd", "vhdx", "xz", "gz", "bz2", "zst", "zip"];

fn images_dir(st: &AppState) -> PathBuf {
    PathBuf::from(&st.cfg.vm_dir).join(".images")
}

async fn list(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mut files: Vec<Value> = vec![];
    for dir in [PathBuf::from(&st.cfg.iso_dir), images_dir(&st)] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                let n = e.file_name().to_string_lossy().to_string();
                let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if n.starts_with('.') || !IMAGE_EXTS.contains(&ext.as_str()) || ext == "part" {
                    continue;
                }
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                files.push(json!({ "name": n, "path": p, "size": size, "kind": if ext == "iso" { "iso" } else { "img" } }));
            }
        }
    }
    files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let v: Vec<Value> = TEMPLATES.iter().map(|t| json!({
        "id": t.id, "label": t.label, "os": t.os, "min_ram": t.min_ram, "ram": t.ram, "cores": t.cores, "disk": t.disk,
        "min_disk": t.min_disk, "needs_user": t.needs_user, "sources": t.sources, "note": t.note,
    })).collect();
    Ok(Json(json!({ "templates": v, "files": files })))
}

#[derive(Deserialize)]
struct Deploy {
    template: String,
    name: String,
    /// auto | iso | img | url
    #[serde(default = "auto_src")]
    source: String,
    /// fichier sur le NAS (ISO ou image disque) pour source = iso / img
    #[serde(default)]
    image: String,
    /// adresse de l'ISO ou de l'image pour source = url
    #[serde(default)]
    url: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    memory_mb: u64,
    #[serde(default)]
    cores: u32,
    #[serde(default)]
    disk_gb: u64,
    /// bridged (IP de votre box) | nat
    #[serde(default = "bridged")]
    network: String,
    #[serde(default)]
    bridge: String,
    /// Windows : « Windows 11 Pro »… ; Mint : cinnamon | xfce | mate
    #[serde(default)]
    edition: String,
    #[serde(default)]
    product_key: String,
    #[serde(default = "yes")]
    autostart: bool,
    /// fr-FR, en-US…
    #[serde(default = "fr")]
    locale: String,
    #[serde(default)]
    ssh_key: String,
}
fn auto_src() -> String { "auto".into() }
fn bridged() -> String { "bridged".into() }
fn yes() -> bool { true }
fn fr() -> String { "fr-FR".into() }

fn valid_user(u: &str) -> bool {
    let mut c = u.chars();
    matches!(c.next(), Some(x) if x.is_ascii_lowercase() || x == '_')
        && u.len() <= 32 && u.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_' || x == '-')
        && !["root", "daemon", "bin", "sys", "admin", "administrator", "guest"].contains(&u)
}

async fn deploy(_a: AdminUser, State(st): State<AppState>, Json(mut d): Json<Deploy>) -> ApiResult<Json<Value>> {
    let t = TEMPLATES.iter().find(|t| t.id == d.template).ok_or_else(|| ApiError::bad("modèle inconnu"))?;
    d.name = safe_name(&d.name)?;
    if load_cfg_pub(&st, &d.name)?.is_some() || virsh(&["dominfo", &d.name]).await.is_ok() {
        return Err(ApiError::bad("une VM porte déjà ce nom"));
    }
    if !t.sources.contains(&d.source.as_str()) {
        return Err(ApiError::bad(format!("source « {} » impossible pour {}", d.source, t.label)));
    }
    match d.source.as_str() {
        "iso" | "img" => {
            let p = crate::files::check_path(&st, &d.image, true)?;
            if !p.is_file() { return Err(ApiError::bad("choisissez un fichier ISO ou image")); }
            d.image = p.to_string_lossy().to_string();
        }
        "url" => {
            if !(d.url.starts_with("https://") || d.url.starts_with("http://")) || d.url.chars().any(|c| c.is_whitespace() || c == '\'' || c == '"') {
                return Err(ApiError::bad("adresse http(s) invalide"));
            }
        }
        _ => {}
    }
    if d.memory_mb == 0 { d.memory_mb = t.ram; }
    if d.cores == 0 { d.cores = t.cores; }
    if d.disk_gb == 0 { d.disk_gb = t.disk; }
    if d.memory_mb < t.min_ram { return Err(ApiError::bad(format!("{} Mo de RAM minimum pour {}", t.min_ram, t.label))); }
    crate::vm::check_memory(&t.label, d.memory_mb)?;
    if d.disk_gb < t.min_disk { return Err(ApiError::bad(format!("{} Go de disque minimum pour {}", t.min_disk, t.label))); }
    if t.needs_user {
        if t.os == "windows" {
            let ok = !d.username.is_empty() && d.username.len() <= 20 && d.username.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))
                && !["administrator", "administrateur", "admin", "guest", "invité"].contains(&d.username.to_lowercase().as_str());
            if !ok { return Err(ApiError::bad("nom d'utilisateur Windows invalide (20 caractères, pas « Administrateur »)")); }
        } else if !valid_user(&d.username) {
            return Err(ApiError::bad("identifiant invalide : minuscules, chiffres, - et _ (pas « root »)"));
        }
        if d.password.chars().count() < 6 { return Err(ApiError::bad("mot de passe : 6 caractères minimum")); }
        if d.password.contains('\n') || d.password.contains('\r') { return Err(ApiError::bad("caractère interdit dans le mot de passe")); }
    }
    if d.ssh_key.contains('\n') || (!d.ssh_key.is_empty() && !d.ssh_key.starts_with("ssh-") && !d.ssh_key.starts_with("ecdsa-")) {
        return Err(ApiError::bad("clé SSH invalide (une seule ligne ssh-ed25519 …)"));
    }
    if !["fr-FR", "en-US", "en-GB", "de-DE", "es-ES", "it-IT", "fr-BE", "fr-CH", "fr-CA"].contains(&d.locale.as_str()) {
        d.locale = "fr-FR".into();
    }
    if t.id == "mint" && !["cinnamon", "xfce", "mate"].contains(&d.edition.as_str()) {
        d.edition = "cinnamon".into();
    }
    if d.bridge.is_empty() {
        d.bridge = crate::network::host_bridges().first().cloned().unwrap_or_else(|| "br0".into());
    }
    let st2 = st.clone();
    let title = format!("Installation automatique : {} (« {} »)", t.label, d.name);
    let job = st.jobs.spawn("vm", &title, move |jobs, jid| async move {
        run_deploy(&st2, &jobs, &jid, d).await
    });
    Ok(Json(json!({ "job": job })))
}

// ---------------------------------------------------------------- étapes

async fn fetch(jobs: &Jobs, jid: &str, url: &str, dest: &FsPath, from: f32, to: f32, label: &str) -> anyhow::Result<()> {
    if dest.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dest.parent().unwrap())?;
    let part = dest.with_extension("part");
    let head = cmd::run("curl", &["-sIL", "--max-time", "20", url]).await.unwrap_or_default();
    let total: u64 = head.lines().filter(|l| l.to_lowercase().starts_with("content-length:")).last()
        .and_then(|l| l.split(':').nth(1)).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let mut child = tokio::process::Command::new("curl").args(["-fL", "--retry", "3", "-s", "-o"]).arg(&part).arg(url).spawn()?;
    loop {
        tokio::select! {
            r = child.wait() => {
                if !r?.success() {
                    let _ = std::fs::remove_file(&part);
                    anyhow::bail!("téléchargement impossible : {url} (le NAS a-t-il accès à Internet ?)");
                }
                break;
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {
                let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                let f = if total > 0 { got as f32 / total as f32 } else { 0.0 };
                jobs.progress(jid, from + (to - from) * f, &format!("{label} : {:.0} Mo{}", got as f64 / 1e6, if total > 0 { format!(" / {:.0} Mo", total as f64 / 1e6) } else { String::new() }));
            }
        }
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}

/// Vérifie l'empreinte publiée par la distribution (SHA256SUMS / SHA512SUMS).
async fn verify(sums_url: &str, file: &FsPath, algo: &str) -> anyhow::Result<()> {
    let sums = cmd::run("curl", &["-fsL", "--max-time", "30", sums_url]).await?;
    let fname = file.file_name().unwrap().to_string_lossy().to_string();
    let want = sums.lines().find(|l| l.trim_end().ends_with(&fname)).and_then(|l| l.split_whitespace().next())
        .ok_or_else(|| anyhow::anyhow!("empreinte introuvable pour {fname}"))?.to_lowercase();
    let out = cmd::run(if algo == "512" { "sha512sum" } else { "sha256sum" }, &[&file.to_string_lossy()]).await?;
    let got = out.split_whitespace().next().unwrap_or("").to_lowercase();
    if got != want {
        let _ = std::fs::remove_file(file);
        anyhow::bail!("image corrompue (empreinte différente) : relancez l'installation");
    }
    Ok(())
}

async fn hash_password(pw: &str) -> anyhow::Result<String> {
    let mut child = tokio::process::Command::new("openssl").args(["passwd", "-6", "-stdin"])
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(format!("{pw}\n").as_bytes()).await?;
    let out = child.wait_with_output().await?;
    let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !h.starts_with("$6$") { anyhow::bail!("chiffrement du mot de passe impossible"); }
    Ok(h)
}

async fn make_iso(dir: &FsPath, out: &FsPath, label: &str) -> anyhow::Result<()> {
    cmd::run("xorriso", &["-as", "mkisofs", "-quiet", "-o", &out.to_string_lossy(), "-V", label, "-J", "-r", &dir.to_string_lossy()]).await?;
    Ok(())
}

fn yaml_str(s: &str) -> String {
    // chaîne YAML entre guillemets simples (le seul échappement est '' )
    format!("'{}'", s.replace('\'', "''"))
}

fn keymap(locale: &str) -> &'static str {
    match locale { "fr-FR" | "fr-CA" => "fr", "fr-BE" => "be", "fr-CH" => "ch", "de-DE" => "de", "es-ES" => "es", "it-IT" => "it", "en-GB" => "gb", _ => "us" }
}

async fn cloud_init_seed(d: &Deploy, vm_dir: &FsPath) -> anyhow::Result<PathBuf> {
    let hash = hash_password(&d.password).await?;
    let loc = d.locale.replace('-', "_");
    let tz = std::fs::read_to_string("/etc/timezone").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "Europe/Paris".into());
    let mut ud = format!(
        "#cloud-config\nhostname: {name}\nfqdn: {name}.local\nmanage_etc_hosts: true\nusers:\n  - name: {user}\n    groups: [sudo, adm]\n    shell: /bin/bash\n    sudo: 'ALL=(ALL) ALL'\n    lock_passwd: false\n    passwd: {hash}\n",
        name = d.name, user = d.username, hash = yaml_str(&hash));
    if !d.ssh_key.is_empty() {
        ud += &format!("    ssh_authorized_keys:\n      - {}\n", yaml_str(&d.ssh_key));
    }
    ud += &format!(
        "ssh_pwauth: true\ndisable_root: true\ntimezone: {tz}\nlocale: {loc}.UTF-8\nkeyboard:\n  layout: {km}\npackage_update: true\npackages:\n  - qemu-guest-agent\n  - avahi-daemon\nruncmd:\n  - [systemctl, enable, --now, qemu-guest-agent]\n  - [sh, -c, 'echo \"Installé par nasbyoni\" > /etc/motd']\n",
        tz = yaml_str(&tz), loc = loc, km = keymap(&d.locale));
    let seed = vm_dir.join("seed");
    let _ = std::fs::remove_dir_all(&seed);
    std::fs::create_dir_all(&seed)?;
    std::fs::write(seed.join("user-data"), ud)?;
    std::fs::write(seed.join("meta-data"), format!("instance-id: {}\nlocal-hostname: {}\n", uuid::Uuid::new_v4(), d.name))?;
    std::fs::write(seed.join("network-config"), "version: 2\nethernets:\n  all:\n    match:\n      name: \"e*\"\n    dhcp4: true\n    dhcp6: true\n")?;
    let iso = vm_dir.join("cloud-init.iso");
    make_iso(&seed, &iso, "cidata").await?;
    if std::env::var("NB_KEEP_SEED").is_err() {
        let _ = std::fs::remove_dir_all(&seed);
    }
    std::fs::set_permissions(&iso, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(iso)
}

fn win_keyboard(locale: &str) -> &'static str {
    match locale { "fr-FR" => "040c:0000040c", "fr-BE" => "080c:0000080c", "fr-CH" => "100c:0000100c", "fr-CA" => "0c0c:00011009", "de-DE" => "0407:00000407", "es-ES" => "0c0a:0000040a", "it-IT" => "0410:00000410", "en-GB" => "0809:00000809", _ => "0409:00000409" }
}

fn win_timezone() -> &'static str {
    let tz = std::fs::read_to_string("/etc/timezone").unwrap_or_default();
    match tz.trim() {
        "Europe/Paris" | "Europe/Brussels" | "Europe/Madrid" => "Romance Standard Time",
        "Europe/Berlin" | "Europe/Zurich" | "Europe/Rome" | "Europe/Amsterdam" | "Europe/Luxembourg" => "W. Europe Standard Time",
        "Europe/London" | "Europe/Lisbon" => "GMT Standard Time",
        "America/Montreal" | "America/Toronto" | "America/New_York" => "Eastern Standard Time",
        "UTC" | "Etc/UTC" => "UTC",
        _ => "Romance Standard Time",
    }
}

/// Clés génériques d'installation publiées par Microsoft (elles n'activent pas Windows).
fn generic_key(edition: &str) -> &'static str {
    let e = edition.to_lowercase();
    let w10 = e.contains("10");
    if e.contains("home") || e.contains("famille") { if w10 { "TX9XD-98N7V-6WMQ6-BX7FG-H8Q99" } else { "YTMG3-N6DKC-DKB77-7M9GH-8HVX7" } }
    else if e.contains("education") { if w10 { "NW6C2-QMPVW-D7KKK-3GKT6-VCFB2" } else { "YNMGQ-8RYV3-4PGQ3-C8XTP-7CFBY" } }
    else if e.contains("enterprise") || e.contains("entreprise") { if w10 { "NPPR9-FWDCX-D2C8J-H872K-2YT43" } else { "XGVPP-NMH47-7TTHJ-W3FW7-8HV2C" } }
    else { "VK7JG-NPHTM-C97JM-9MPGT-3V66T" }
}

fn autounattend(d: &Deploy, tpl: &str) -> String {
    let user = esc(&d.username);
    let pw = esc(&d.password);
    let ver = if tpl == "win10" { "10" } else { "11" };
    // l'édition doit correspondre à la version de l'ISO (« Windows 10 Pro » dans une ISO de Windows 10)
    let edition = if d.edition.is_empty() { format!("Windows {ver} Pro") } else { d.edition.replace("Windows 11", &format!("Windows {ver}")).replace("Windows 10", &format!("Windows {ver}")) };
    let key = if d.product_key.trim().is_empty() { generic_key(&edition).to_string() } else { d.product_key.trim().to_uppercase() };
    let loc = &d.locale;
    let kb = win_keyboard(loc);
    let arch = "processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
    let computer: String = d.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(15).collect();
    // à la 1re session : pilotes + agent invité virtio depuis le CD virtio-win, puis réseau virtio
    let first = r#"cmd /c for %d in (D E F G H I J K) do @if exist %d:\virtio-win-guest-tools.exe start "" /wait %d:\virtio-win-guest-tools.exe /install /passive /norestart"#;
    format!(r#"<?xml version="1.0" encoding="utf-8"?>
<!-- généré par nasbyoni : installation automatique de Windows -->
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-International-Core-WinPE" {arch}>
      <SetupUILanguage><UILanguage>{loc}</UILanguage></SetupUILanguage>
      <InputLocale>{kb}</InputLocale><SystemLocale>{loc}</SystemLocale><UILanguage>{loc}</UILanguage><UserLocale>{loc}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Setup" {arch}>
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>2</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>3</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
      </RunSynchronous>
      <DiskConfiguration>
        <Disk wcm:action="add">
          <DiskID>0</DiskID><WillWipeDisk>true</WillWipeDisk>
          <CreatePartitions>
            <CreatePartition wcm:action="add"><Order>1</Order><Type>EFI</Type><Size>260</Size></CreatePartition>
            <CreatePartition wcm:action="add"><Order>2</Order><Type>MSR</Type><Size>16</Size></CreatePartition>
            <CreatePartition wcm:action="add"><Order>3</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>
          </CreatePartitions>
          <ModifyPartitions>
            <ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>FAT32</Format><Label>System</Label></ModifyPartition>
            <ModifyPartition wcm:action="add"><Order>2</Order><PartitionID>3</PartitionID><Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter></ModifyPartition>
          </ModifyPartitions>
        </Disk>
      </DiskConfiguration>
      <ImageInstall><OSImage>
        <InstallFrom><MetaData wcm:action="add"><Key>/IMAGE/NAME</Key><Value>{edition}</Value></MetaData></InstallFrom>
        <InstallTo><DiskID>0</DiskID><PartitionID>3</PartitionID></InstallTo>
      </OSImage></ImageInstall>
      <UserData>
        <AcceptEula>true</AcceptEula>
        <ProductKey><Key>{key}</Key><WillShowUI>OnError</WillShowUI></ProductKey>
      </UserData>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Shell-Setup" {arch}>
      <ComputerName>{computer}</ComputerName>
      <TimeZone>{tz}</TimeZone>
    </component>
    <component name="Microsoft-Windows-Deployment" {arch}>
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-International-Core" {arch}>
      <InputLocale>{kb}</InputLocale><SystemLocale>{loc}</SystemLocale><UILanguage>{loc}</UILanguage><UserLocale>{loc}</UserLocale>
    </component>
    <component name="Microsoft-Windows-Shell-Setup" {arch}>
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
        <HideLocalAccountScreen>true</HideLocalAccountScreen>
        <ProtectYourPC>3</ProtectYourPC>
      </OOBE>
      <UserAccounts><LocalAccounts>
        <LocalAccount wcm:action="add">
          <Name>{user}</Name><DisplayName>{user}</DisplayName><Group>Administrators</Group>
          <Password><Value>{pw}</Value><PlainText>true</PlainText></Password>
        </LocalAccount>
      </LocalAccounts></UserAccounts>
      <AutoLogon>
        <Enabled>true</Enabled><LogonCount>1</LogonCount><Username>{user}</Username>
        <Password><Value>{pw}</Value><PlainText>true</PlainText></Password>
      </AutoLogon>
      <FirstLogonCommands>
        <SynchronousCommand wcm:action="add"><Order>1</Order><CommandLine>{first}</CommandLine><Description>Pilotes et agent virtio</Description></SynchronousCommand>
        <SynchronousCommand wcm:action="add"><Order>2</Order><CommandLine>reg add "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon" /v AutoLogonCount /t REG_DWORD /d 0 /f</CommandLine></SynchronousCommand>
        <SynchronousCommand wcm:action="add"><Order>3</Order><CommandLine>powercfg /change standby-timeout-ac 0</CommandLine></SynchronousCommand>
        <SynchronousCommand wcm:action="add"><Order>4</Order><CommandLine>reg add "HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server" /v fDenyTSConnections /t REG_DWORD /d 0 /f</CommandLine><Description>Bureau à distance</Description></SynchronousCommand>
        <SynchronousCommand wcm:action="add"><Order>5</Order><CommandLine>netsh advfirewall firewall set rule group="@FirewallAPI.dll,-28752" new enable=Yes</CommandLine></SynchronousCommand>
      </FirstLogonCommands>
    </component>
  </settings>
</unattend>
"#, tz = win_timezone())
}

async fn agent_ping(name: &str) -> bool {
    virsh(&["qemu-agent-command", name, r#"{"execute":"guest-ping"}"#, "--timeout", "5"]).await.is_ok()
}

/// Retire un CD de la VM (configuration + VM en cours) et de sa fiche.
async fn eject(st: &AppState, name: &str, iso: &FsPath) {
    let p = iso.to_string_lossy().to_string();
    if let Ok(bl) = virsh(&["domblklist", name]).await {
        if let Some(t) = bl.lines().find(|l| l.split_whitespace().nth(1) == Some(p.as_str())).and_then(|l| l.split_whitespace().next()) {
            let _ = virsh(&["change-media", name, t, "--eject", "--live", "--config", "--force"]).await;
        }
    }
    if let Ok(Some(mut c)) = load_cfg_pub(st, name) {
        for cd in c.cdroms.iter_mut() {
            if cd.iso.as_deref() == Some(p.as_str()) { cd.iso = None; cd.boot_order = None; }
        }
        let _ = save_cfg_pub(st, &c);
    }
}

/// Fichier source réel : ISO ou image disque, déjà sur le NAS.
enum Src {
    Iso(PathBuf),
    Disk(PathBuf),
}

/// Une ISO 9660 porte « CD001 » à l'octet 0x8001.
fn is_iso(p: &FsPath) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let mut b = [0u8; 5];
    f.seek(SeekFrom::Start(0x8001)).is_ok() && f.read_exact(&mut b).is_ok() && &b == b"CD001"
}

fn file_name_from_url(url: &str) -> String {
    let n = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
    let n: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || "._-+".contains(*c)).collect();
    if n.is_empty() || n.starts_with('.') { "image.img".into() } else { n }
}

/// .xz / .gz / .bz2 / .zst / .zip → fichier décompressé à côté (gardé en cache).
async fn decompress(jobs: &Jobs, jid: &str, p: &FsPath) -> anyhow::Result<PathBuf> {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let tool: &[&str] = match ext.as_str() {
        "xz" => &["xz", "-dc"],
        "gz" => &["gzip", "-dc"],
        "bz2" => &["bzip2", "-dc"],
        "zst" => &["zstd", "-dc"],
        "zip" => &["unzip", "-p"],
        _ => return Ok(p.to_path_buf()),
    };
    let out = p.with_extension("");
    if out.exists() {
        return Ok(out);
    }
    jobs.progress(jid, 55.0, "décompression de l'image");
    let part = out.with_extension("unpack");
    let f = std::fs::File::create(&part)?;
    let st = tokio::process::Command::new(tool[0]).args(&tool[1..]).arg(p).stdout(std::process::Stdio::from(f)).status().await?;
    if !st.success() {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("décompression impossible ({})", p.display());
    }
    std::fs::rename(&part, &out)?;
    Ok(out)
}

async fn latest_mint(edition: &str) -> anyhow::Result<(String, String, String)> {
    let html = cmd::run("curl", &["-fsL", "--max-time", "30", MINT_MIRROR]).await?;
    let mut vers: Vec<(Vec<u32>, String)> = vec![];
    for cap in html.split("href=\"").skip(1) {
        let v = cap.split('/').next().unwrap_or("");
        if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.') {
            vers.push((v.split('.').filter_map(|x| x.parse().ok()).collect(), v.to_string()));
        }
    }
    vers.sort();
    let v = vers.last().map(|x| x.1.clone()).ok_or_else(|| anyhow::anyhow!("version de Linux Mint introuvable sur le miroir"))?;
    let file = format!("linuxmint-{v}-{edition}-64bit.iso");
    Ok((format!("{MINT_MIRROR}{v}/{file}"), format!("{MINT_MIRROR}{v}/sha256sum.txt"), file))
}

/// Récupère la source choisie : téléchargement officiel, fichier du NAS, ou adresse donnée.
async fn resolve_source(st: &AppState, jobs: &Jobs, jid: &str, t: &Tpl, d: &Deploy) -> anyhow::Result<Src> {
    let img = images_dir(st);
    let p: PathBuf = match d.source.as_str() {
        "auto" => match t.id {
            "debian13" | "ubuntu2404" => {
                let (url, sums, algo, file) = if t.id == "debian13" {
                    (DEBIAN_URL, DEBIAN_SUMS, "512", "debian-13-genericcloud-amd64.qcow2")
                } else {
                    (UBUNTU_URL, UBUNTU_SUMS, "256", "noble-server-cloudimg-amd64.img")
                };
                let src = img.join(file);
                let fresh = !src.exists();
                fetch(jobs, jid, url, &src, 0.0, 55.0, "Téléchargement de l'image officielle").await?;
                if fresh {
                    jobs.progress(jid, 57.0, "vérification de l'empreinte");
                    verify(sums, &src, algo).await?;
                }
                return Ok(Src::Disk(src));
            }
            "mint" => {
                jobs.progress(jid, 1.0, "recherche de la dernière version de Linux Mint");
                let (url, sums, file) = latest_mint(&d.edition).await?;
                let src = PathBuf::from(&st.cfg.iso_dir).join(&file);
                let fresh = !src.exists();
                fetch(jobs, jid, &url, &src, 2.0, 55.0, "Téléchargement de Linux Mint").await?;
                if fresh {
                    jobs.progress(jid, 57.0, "vérification de l'empreinte");
                    verify(&sums, &src, "256").await?;
                }
                return Ok(Src::Iso(src));
            }
            _ => anyhow::bail!("pas de téléchargement automatique pour ce système : choisissez une ISO ou une adresse"),
        },
        "url" => {
            let name = file_name_from_url(&d.url);
            let iso = name.to_lowercase().ends_with(".iso");
            let dest = if iso { PathBuf::from(&st.cfg.iso_dir).join(&name) } else { img.join(&name) };
            fetch(jobs, jid, &d.url, &dest, 0.0, 55.0, &format!("Téléchargement de {name}")).await?;
            decompress(jobs, jid, &dest).await?
        }
        _ => decompress(jobs, jid, FsPath::new(&d.image)).await?,
    };
    Ok(if is_iso(&p) { Src::Iso(p) } else { Src::Disk(p) })
}

/// Liste les noyaux / initrd présents dans une ISO (pour savoir comment la démarrer).
async fn iso_find(iso: &FsPath, pattern: &str) -> Vec<String> {
    let (_, out, _) = cmd::try_run("xorriso", &["-indev", &iso.to_string_lossy(), "-find", "/", "-type", "f", "-name", pattern]).await;
    out.lines().map(|l| l.trim().trim_matches('\'').to_string()).filter(|l| l.starts_with('/')).collect()
}

/// Copie de l'ISO avec nos fichiers ajoutés et une entrée de démarrage automatique en tête de GRUB.
async fn remaster(iso: &FsPath, out: &FsPath, work: &FsPath, entry: &str, extra: &[(PathBuf, String)]) -> anyhow::Result<()> {
    let grub = work.join("grub.cfg");
    cmd::run("xorriso", &["-osirrox", "on", "-indev", &iso.to_string_lossy(), "-extract", "/boot/grub/grub.cfg", &grub.to_string_lossy()]).await
        .map_err(|_| anyhow::anyhow!("cette ISO ne démarre pas en UEFI avec GRUB : installation automatique impossible"))?;
    let orig = std::fs::read_to_string(&grub)?;
    let _ = std::fs::set_permissions(&grub, std::os::unix::fs::PermissionsExt::from_mode(0o644));
    // notre entrée en premier ; les réglages en dernier l'emportent sur ceux de l'ISO
    std::fs::write(&grub, format!("menuentry \"nasbyoni : installation automatique\" {{\n{entry}\n}}\n\n{orig}\n\nset default=0\nset timeout=1\n"))?;
    let mut args: Vec<String> = vec!["-indev".into(), iso.to_string_lossy().into(), "-outdev".into(), out.to_string_lossy().into(),
        "-map".into(), grub.to_string_lossy().into(), "/boot/grub/grub.cfg".into()];
    for (local, dest) in extra {
        args.extend(["-map".into(), local.to_string_lossy().into(), dest.clone()]);
    }
    args.extend(["-boot_image".into(), "any".into(), "replay".into()]);
    cmd::run_owned("xorriso", &args).await?;
    Ok(())
}

fn tz_name() -> String {
    std::fs::read_to_string("/etc/timezone").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "Europe/Paris".into())
}

fn debian_preseed(d: &Deploy, hash: &str) -> String {
    let loc = d.locale.replace('-', "_");
    format!(r#"# nasbyoni : installation automatique de Debian
d-i debian-installer/locale string {loc}.UTF-8
d-i keyboard-configuration/xkb-keymap select {km}
d-i netcfg/choose_interface select auto
d-i netcfg/get_hostname string {name}
d-i netcfg/get_domain string local
d-i netcfg/hostname string {name}
d-i mirror/country string manual
d-i mirror/http/hostname string deb.debian.org
d-i mirror/http/directory string /debian
d-i mirror/http/proxy string
d-i passwd/root-login boolean false
d-i passwd/user-fullname string {user}
d-i passwd/username string {user}
d-i passwd/user-password-crypted password {hash}
d-i clock-setup/utc boolean true
d-i time/zone string {tz}
d-i clock-setup/ntp boolean true
d-i partman-auto/method string regular
d-i partman-auto/choose_recipe select atomic
d-i partman-partitioning/confirm_write_new_label boolean true
d-i partman/choose_partition select finish
d-i partman/confirm boolean true
d-i partman/confirm_nooverwrite boolean true
d-i partman-efi/non_efi_system boolean true
d-i apt-setup/cdrom/set-first boolean false
d-i apt-setup/disable-cdrom-entries boolean true
tasksel tasksel/first multiselect standard, ssh-server
d-i pkgsel/include string qemu-guest-agent sudo avahi-daemon
d-i pkgsel/upgrade select safe-upgrade
popularity-contest popularity-contest/participate boolean false
d-i grub-installer/only_debian boolean true
d-i grub-installer/bootdev string default
d-i finish-install/reboot_in_progress note
d-i preseed/late_command string in-target usermod -aG sudo {user}; in-target systemctl enable qemu-guest-agent
"#, km = keymap(&d.locale), name = d.name, user = d.username, tz = tz_name())
}

fn mint_preseed(d: &Deploy, hash: &str) -> String {
    let loc = d.locale.replace('-', "_");
    format!(r#"# nasbyoni : installation automatique de Linux Mint (ubiquity)
d-i debian-installer/locale string {loc}.UTF-8
d-i localechooser/supported-locales multiselect {loc}.UTF-8
d-i keyboard-configuration/layoutcode string {km}
d-i keyboard-configuration/xkb-keymap select {km}
d-i time/zone string {tz}
d-i clock-setup/utc boolean true
d-i netcfg/get_hostname string {name}
d-i passwd/user-fullname string {user}
d-i passwd/username string {user}
d-i passwd/user-password-crypted password {hash}
d-i user-setup/allow-password-weak boolean true
d-i user-setup/encrypt-home boolean false
d-i passwd/auto-login boolean false
d-i partman-auto/method string regular
d-i partman-auto/choose_recipe select atomic
d-i partman-partitioning/confirm_write_new_label boolean true
d-i partman/choose_partition select finish
d-i partman/confirm boolean true
d-i partman/confirm_nooverwrite boolean true
d-i partman-efi/non_efi_system boolean true
ubiquity ubiquity/use_nonfree boolean true
ubiquity ubiquity/success_command string in-target sh -c 'apt-get update; apt-get install -y qemu-guest-agent spice-vdagent; systemctl enable qemu-guest-agent' || true
ubiquity ubiquity/reboot boolean true
"#, km = keymap(&d.locale), name = d.name, user = d.username, tz = tz_name())
}

fn ubuntu_autoinstall(d: &Deploy, hash: &str) -> String {
    let loc = d.locale.replace('-', "_");
    let mut s = format!(
        "#cloud-config\nautoinstall:\n  version: 1\n  locale: {loc}.UTF-8\n  keyboard:\n    layout: {km}\n  timezone: {tz}\n  identity:\n    hostname: {name}\n    username: {user}\n    password: {hash}\n  ssh:\n    install-server: true\n    allow-pw: true\n",
        km = keymap(&d.locale), tz = yaml_str(&tz_name()), name = d.name, user = d.username, hash = yaml_str(hash));
    if !d.ssh_key.is_empty() {
        s += &format!("    authorized-keys:\n      - {}\n", yaml_str(&d.ssh_key));
    }
    s += "  storage:\n    layout:\n      name: direct\n  packages:\n    - qemu-guest-agent\n    - avahi-daemon\n  late-commands:\n    - curtin in-target -- systemctl enable qemu-guest-agent\n  shutdown: reboot\n";
    s
}

/// Prépare une ISO Linux qui s'installe seule (Debian : preseed ; Ubuntu : autoinstall ; Mint : ubiquity).
async fn auto_linux_iso(t: &Tpl, d: &Deploy, iso: &FsPath, vm_dir: &FsPath) -> anyhow::Result<PathBuf> {
    let hash = hash_password(&d.password).await?;
    let work = vm_dir.join("remaster");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let kernels = iso_find(iso, "vmlinuz*").await;
    let initrds = iso_find(iso, "initrd*").await;
    let pick = |list: &Vec<String>, dir: &str| list.iter().filter(|k| k.starts_with(dir) && !k.contains("gtk") && !k.contains("xen")).min_by_key(|k| k.len()).cloned();
    let out = vm_dir.join("installation-auto.iso");
    let km = keymap(&d.locale);
    let loc = d.locale.replace('-', "_");
    if let (Some(k), Some(i)) = (pick(&kernels, "/install.amd/"), pick(&initrds, "/install.amd/")) {
        // ISO Debian (netinst / DVD)
        let seed = work.join("nasbyoni.seed");
        std::fs::write(&seed, debian_preseed(d, &hash))?;
        let entry = format!("  linux {k} auto=true priority=critical locale={loc}.UTF-8 keymap={km} hostname={} domain=local preseed/file=/cdrom/nasbyoni.seed ---\n  initrd {i}", d.name);
        remaster(iso, &out, &work, &entry, &[(seed, "/nasbyoni.seed".into())]).await?;
    } else if let (Some(k), Some(i)) = (pick(&kernels, "/casper/"), pick(&initrds, "/casper/")) {
        if t.id == "mint" || iso_find(iso, "*.seed").await.iter().any(|s| s.contains("linuxmint")) {
            let seed = work.join("nasbyoni.seed");
            std::fs::write(&seed, mint_preseed(d, &hash))?;
            let entry = format!("  linux {k} file=/cdrom/preseed/nasbyoni.seed boot=casper automatic-ubiquity noprompt quiet splash locale={loc}.UTF-8 ---\n  initrd {i}");
            remaster(iso, &out, &work, &entry, &[(seed, "/preseed/nasbyoni.seed".into())]).await?;
        } else {
            // Ubuntu Server (subiquity)
            let ud = work.join("user-data");
            let md = work.join("meta-data");
            std::fs::write(&ud, ubuntu_autoinstall(d, &hash))?;
            std::fs::write(&md, format!("instance-id: {}\n", uuid::Uuid::new_v4()))?;
            let entry = format!("  linux {k} autoinstall ds=nocloud\\;s=/cdrom/nocloud/ ---\n  initrd {i}");
            remaster(iso, &out, &work, &entry, &[(ud, "/nocloud/user-data".into()), (md, "/nocloud/meta-data".into())]).await?;
        }
    } else {
        anyhow::bail!("ISO non reconnue pour une installation automatique (ni Debian, ni Ubuntu, ni Mint) : utilisez le modèle « Autre système »");
    }
    let _ = std::fs::remove_dir_all(&work);
    // contient le mot de passe haché : lisible par root seulement, supprimée après l'installation
    std::fs::set_permissions(&out, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(out)
}

async fn virtual_size(p: &FsPath) -> u64 {
    cmd::run("qemu-img", &["info", "-U", "--output=json", &p.to_string_lossy()]).await.ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["virtual-size"].as_u64()).unwrap_or(0)
}

async fn run_deploy(st: &AppState, jobs: &Jobs, jid: &str, d: Deploy) -> anyhow::Result<String> {
    let t = TEMPLATES.iter().find(|t| t.id == d.template).unwrap();
    let vm_dir = PathBuf::from(&st.cfg.vm_dir).join(&d.name);
    std::fs::create_dir_all(&vm_dir)?;
    let disk = vm_dir.join("disk0.qcow2");
    let nic = |model: &str| VmNic {
        mode: if d.network == "nat" { "nat".into() } else { "bridged".into() },
        network: if d.network == "nat" { "default".into() } else { String::new() },
        bridge: d.bridge.clone(), model: model.into(), mac: String::new(), connected: true, boot_order: None,
    };
    let base: Value = json!({
        "name": d.name, "description": format!("{} — créée par nasbyoni", t.label), "os_type": if t.os == "other" { "linux" } else { t.os },
        "memory_mb": d.memory_mb, "cores": d.cores, "sockets": 1, "threads": 1, "autostart": d.autostart, "template": t.id,
        "keep_running": false, "on_crash": "restart", "display": "vnc",
    });
    let mut c: VmConfig = serde_json::from_value(base)?;
    let empty_disk = |bus: &str| -> anyhow::Result<VmDisk> {
        let mut x: VmDisk = serde_json::from_value(json!({}))?;
        x.size_gb = d.disk_gb;
        x.bus = bus.into();
        x.boot_order = Some(1);
        Ok(x)
    };
    let cd = |p: &FsPath, boot: Option<u32>| VmCdrom { iso: Some(p.to_string_lossy().into()), bus: "sata".into(), boot_order: boot };
    let mut temp_isos: Vec<PathBuf> = vec![];
    let mut eject_after: Vec<PathBuf> = vec![];
    // automatisé = on attend l'agent invité ; sinon l'utilisateur installe dans la console
    let mut automated = true;
    c.firmware = "uefi".into();
    c.secure_boot = false;
    c.video = "virtio".into();

    let src = resolve_source(st, jobs, jid, t, &d).await?;
    match (&src, t.os) {
        (Src::Disk(p), "windows") => {
            let _ = p;
            anyhow::bail!("Windows s'installe depuis son ISO officielle : choisissez un fichier .iso");
        }
        (Src::Disk(p), _) => {
            jobs.progress(jid, 62.0, "création du disque de la VM");
            cmd::run("qemu-img", &["convert", "-p", "-O", "qcow2", &p.to_string_lossy(), &disk.to_string_lossy()]).await?;
            let want = d.disk_gb * 1024 * 1024 * 1024;
            if virtual_size(&disk).await < want {
                cmd::run("qemu-img", &["resize", &disk.to_string_lossy(), &format!("{}G", d.disk_gb)]).await?;
            }
            let mut x = empty_disk("virtio")?;
            x.path = disk.to_string_lossy().into();
            c.disks = vec![x];
            c.nics = vec![nic("virtio")];
            if t.needs_user && t.id != "mint" {
                // les images cloud lisent ce disque de configuration au premier démarrage
                jobs.progress(jid, 70.0, "configuration cloud-init");
                let seed = cloud_init_seed(&d, &vm_dir).await?;
                c.cdroms = vec![cd(&seed, None)];
                temp_isos.push(seed);
            } else {
                automated = false;
            }
        }
        (Src::Iso(iso), "windows") => {
            let img = images_dir(st);
            let virtio = img.join("virtio-win.iso");
            fetch(jobs, jid, VIRTIO_URL, &virtio, 58.0, 68.0, "Téléchargement des pilotes virtio-win").await?;
            jobs.progress(jid, 70.0, "fichier de réponses Windows");
            let dir = vm_dir.join("unattend");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("autounattend.xml"), autounattend(&d, t.id))?;
            let un = vm_dir.join("autounattend.iso");
            make_iso(&dir, &un, "UNATTEND").await?;
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::set_permissions(&un, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
            temp_isos.push(un.clone());
            eject_after.push(iso.clone());
            eject_after.push(virtio.clone());
            c.secure_boot = t.id == "win11";
            c.tpm = t.id == "win11";
            c.hyperv = true;
            c.clock = "localtime".into();
            c.video = "qxl".into();
            c.sound = "ich9".into();
            // SATA + e1000e : Windows les reconnaît sans pilote pendant l'installation
            c.disks = vec![empty_disk("sata")?];
            c.cdroms = vec![cd(iso, Some(2)), cd(&virtio, None), cd(&un, None)];
            c.nics = vec![nic("e1000e")];
        }
        (Src::Iso(iso), _) if t.needs_user => {
            jobs.progress(jid, 62.0, "préparation de l'installation automatique");
            let auto = auto_linux_iso(t, &d, iso, &vm_dir).await?;
            temp_isos.push(auto.clone());
            c.disks = vec![empty_disk("virtio")?];
            c.cdroms = vec![cd(&auto, Some(2))];
            c.nics = vec![nic("virtio")];
        }
        (Src::Iso(iso), _) => {
            // « Autre système » : on démarre sur l'ISO, l'installation se fait dans la console
            automated = false;
            c.disks = vec![empty_disk("virtio")?];
            c.cdroms = vec![cd(iso, Some(2))];
            c.nics = vec![nic("virtio")];
            c.video = "vga".into();
        }
    }

    c.normalize();
    prepare_disks_pub(st, &mut c).await?;
    ensure_networks_pub(&c).await;
    define_pub(st, &c).await?;
    save_cfg_pub(st, &c).map_err(|e| anyhow::anyhow!(e.message))?;
    jobs.progress(jid, 75.0, "démarrage de la VM");
    virsh(&["start", &c.name]).await?;

    if t.os == "windows" {
        // le disque est vide, la VM passe sur le DVD : « Appuyez sur une touche » est validé pour vous
        for _ in 0..25 {
            let _ = virsh(&["send-key", &c.name, "KEY_ENTER"]).await;
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    }
    if !automated {
        return Ok(format!("La VM « {} » a démarré : ouvrez sa console pour terminer l'installation ou l'utiliser.", c.name));
    }

    // attente de l'agent invité = installation terminée
    let max: u64 = match (&src, t.os) { (_, "windows") => 120, (Src::Iso(_), _) => 60, _ => 25 };
    let start = std::time::Instant::now();
    let mut ok = false;
    while start.elapsed() < Duration::from_secs(max * 60) {
        let mins = start.elapsed().as_secs() / 60;
        let pct = 75.0 + 24.0 * (start.elapsed().as_secs_f32() / (max as f32 * 60.0)).min(1.0);
        jobs.progress(jid, pct, &format!("installation en cours ({mins} min) — vous pouvez la regarder dans la console de la VM"));
        if agent_ping(&c.name).await {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
    // les fichiers contenant le mot de passe sont retirés et supprimés dès que possible
    for iso in &temp_isos {
        eject(st, &c.name, iso).await;
        let _ = std::fs::remove_file(iso);
    }
    for iso in &eject_after {
        eject(st, &c.name, iso).await;
    }
    let ips = crate::vm::vm_ips(&c.name).await;
    let ip = ips.iter().find_map(|v| v["ip"].as_str().map(String::from)).unwrap_or_else(|| "(voir Machines virtuelles)".into());
    if !ok {
        return Ok(format!("La VM « {} » est créée mais ne répond pas encore : ouvrez sa console pour voir où en est l'installation.", c.name));
    }
    Ok(if t.os == "windows" {
        format!("{} est installé dans « {} ». Compte : {} — Bureau à distance : {}", t.label, c.name, d.username, ip)
    } else {
        format!("« {} » est prête : ssh {}@{}", c.name, d.username, ip)
    })
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/vms/templates", get(list))
        .route("/vms/templates/deploy", post(deploy))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources() {
        assert_eq!(file_name_from_url("https://x.org/a/linuxmint-22.1-cinnamon-64bit.iso?dl=1"), "linuxmint-22.1-cinnamon-64bit.iso");
        assert_eq!(file_name_from_url("https://x.org/"), "image.img");
        assert!(!is_iso(std::path::Path::new("/etc/hostname")));
        let d: Deploy = serde_json::from_value(json!({ "template": "debian13", "name": "deb", "username": "jean", "password": "x" })).unwrap();
        let p = debian_preseed(&d, "$6$abc");
        assert!(p.contains("passwd/username string jean") && p.contains("user-password-crypted password $6$abc"));
        let u = ubuntu_autoinstall(&d, "$6$abc");
        let y: serde_yaml::Value = serde_yaml::from_str(&u).unwrap();
        assert_eq!(y["autoinstall"]["identity"]["username"].as_str(), Some("jean"));
        assert!(mint_preseed(&d, "$6$abc").contains("ubiquity/reboot boolean true"));
        assert!(TEMPLATES.iter().all(|t| t.id != "haos"));
    }
    #[tokio::test]
    async fn seed() {
        std::env::set_var("NB_KEEP_SEED", "1");
        let d: Deploy = serde_json::from_value(json!({ "template": "debian13", "name": "deb", "username": "jean", "password": "it's 'secret'" })).unwrap();
        let dir = std::path::PathBuf::from("/tmp/nb-seed-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = cloud_init_seed(&d, &dir).await;
        assert!(dir.join("seed/user-data").exists());
        // xorriso n'est pas forcément présent sur la machine de test (il l'est dans l'ISO)
        if std::process::Command::new("xorriso").arg("-version").output().is_ok() {
            r.unwrap();
            assert!(dir.join("cloud-init.iso").exists());
        }
    }
    #[test]
    fn unattend_escapes() {
        let d: Deploy = serde_json::from_value(json!({ "template": "win11", "name": "win", "username": "Jean", "password": "a<b&\"c" })).unwrap();
        let x = autounattend(&d, "win11");
        assert!(autounattend(&d, "win10").contains("Windows 10 Pro"));
        assert!(x.contains("a&lt;b&amp;&quot;c"));
        assert!(x.contains("Windows 11 Pro"));
        assert!(valid_user("jean-pierre") && !valid_user("root") && !valid_user("Jean"));
        assert_eq!(yaml_str("it's"), "'it''s'");
        std::fs::write("/tmp/autounattend-test.xml", &x).unwrap();
        let mut c: VmConfig = serde_json::from_value(json!({ "name": "x", "os_type": "linux", "memory_mb": 1024, "cores": 2, "sockets": 1, "threads": 1,
            "autostart": true, "template": "debian13", "keep_running": false, "on_crash": "restart", "display": "vnc", "watchdog": true })).unwrap();
        c.disks = vec![VmDisk { path: "/DATA/VMs/x/disk0.qcow2".into(), size_gb: 20, ..serde_json::from_value(json!({})).unwrap() }];
        c.normalize();
        let xml = c.to_xml();
        assert!(xml.contains("<on_crash>restart</on_crash>") && xml.contains("i6300esb"));
        // configuration Windows 11 telle que créée en 1 clic (pour vérification avec virsh)
        let mut w: VmConfig = serde_json::from_value(json!({ "name": "win-test", "os_type": "windows", "memory_mb": 2048, "cores": 2, "sockets": 1, "threads": 1,
            "firmware": "uefi", "secure_boot": true, "tpm": true, "video": "qxl", "clock": "localtime", "hyperv": true, "display": "vnc" })).unwrap();
        w.disks = vec![VmDisk { path: "/DATA/VMs/win-test/disk0.qcow2".into(), size_gb: 20, bus: "sata".into(), ..serde_json::from_value(json!({})).unwrap() }];
        w.normalize();
        std::fs::write("/tmp/win-test.xml", w.to_xml()).unwrap();
    }
}
