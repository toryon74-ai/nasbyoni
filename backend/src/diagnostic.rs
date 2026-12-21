//! Diagnostic du NAS : un clic pour vérifier que tout marche (services, réseau, disques, espace, heure…)
//! et, quand c'est possible, un bouton « Réparer ».

use crate::{
    auth::AdminUser,
    cmd,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{extract::State, routing::{get, post}, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

fn item(group: &str, label: &str, status: &str, detail: impl Into<String>, fix: Option<String>) -> Value {
    json!({ "group": group, "label": label, "status": status, "detail": detail.into(), "fix": fix })
}

async fn active(unit: &str) -> bool {
    crate::system::service_active(unit).await
}

async fn run(st: &AppState) -> Vec<Value> {
    let mut v = vec![];
    let dev = st.cfg.dev_mode;

    // --- réseau
    let ips = cmd::run("hostname", &["-I"]).await.unwrap_or_default();
    let ipv4: Vec<&str> = ips.split_whitespace().filter(|i| !i.contains(':') && !i.starts_with("172.17.") && !i.starts_with("192.168.122.")).collect();
    v.push(if ipv4.is_empty() {
        item("Réseau", "Adresse IP", "error", "aucune adresse IPv4 : vérifiez le câble ou le réseau de la VM", Some("network".into()))
    } else {
        item("Réseau", "Adresse IP", "ok", ipv4.join(", "), None)
    });
    let gw = cmd::run("ip", &["-4", "route", "show", "default"]).await.unwrap_or_default();
    v.push(if gw.trim().is_empty() {
        item("Réseau", "Passerelle (box)", "error", "pas de route vers Internet", Some("network".into()))
    } else {
        item("Réseau", "Passerelle (box)", "ok", gw.split_whitespace().nth(2).unwrap_or("").to_string(), None)
    });
    let dns = cmd::try_run("getent", &["hosts", "github.com"]).await.0 == 0;
    v.push(item("Réseau", "Résolution des noms (DNS)", if dns { "ok" } else { "error" },
        if dns { "fonctionne" } else { "github.com introuvable : DNS mal réglé (touche 7 sur l'écran du NAS, ou appli Réseau)" }, None));
    let (code, out, _) = cmd::try_run("curl", &["-s", "-o", "/dev/null", "-w", "%{http_code}", "--max-time", "8", "https://api.github.com"]).await;
    let web = code == 0 && !out.starts_with('0');
    v.push(item("Réseau", "Accès à Internet", if web { "ok" } else { "warn" },
        if web { "GitHub joignable (mises à jour, boutique)".to_string() } else { "Internet injoignable : mises à jour et boutique indisponibles".to_string() }, None));

    // --- heure
    let ntp = cmd::run("timedatectl", &["show", "-p", "NTPSynchronized", "--value"]).await.unwrap_or_default();
    v.push(if ntp.trim() == "yes" {
        item("Système", "Heure synchronisée", "ok", cmd::run("date", &["+%d/%m/%Y %H:%M"]).await.unwrap_or_default().trim().to_string(), None)
    } else {
        item("Système", "Heure synchronisée", "warn", "l'heure n'est pas synchronisée (2FA, certificats et sauvegardes peuvent échouer)", Some("ntp".into()))
    });

    // --- mémoire
    let (total, avail) = crate::vm::host_memory_mb();
    if total > 0 {
        let pct = avail * 100 / total;
        v.push(item("Système", "Mémoire libre", if pct < 5 { "error" } else if pct < 12 { "warn" } else { "ok" },
            format!("{:.1} Go libres sur {:.1} Go", avail as f64 / 1024.0, total as f64 / 1024.0), None));
    }

    // --- services
    let shares = crate::shares::load(st);
    let mut svcs: Vec<(&str, &str, bool)> = vec![("docker", "Docker (applications)", true), ("libvirtd", "Machines virtuelles", true)];
    if shares.iter().any(|s| s.smb) { svcs.push(("smbd", "Partages SMB (Windows / Mac)", true)); }
    if shares.iter().any(|s| s.nfs) { svcs.push(("nfs-server", "Partages NFS", true)); }
    if shares.iter().any(|s| s.ftp) { svcs.push(("vsftpd", "FTP", true)); }
    if crate::db::get_setting(&st.db(), "ssh_enabled").as_deref() != Some("0") { svcs.push(("ssh", "SSH / SFTP", false)); }
    for (unit, label, important) in svcs {
        let ok = active(unit).await;
        let st_ = if ok { "ok" } else if important { "error" } else { "warn" };
        v.push(item("Services", label, st_, if ok { "en marche".to_string() } else { format!("arrêté ({unit})") },
            if ok { None } else { Some(format!("start:{unit}")) }));
    }

    // --- disques et volumes
    for p in crate::storage::load_pools(st) {
        let mounted = cmd::try_run("mountpoint", &["-q", &p.mountpoint]).await.0 == 0 || dev;
        if !mounted {
            v.push(item("Stockage", &format!("Volume {}", p.name), "error", format!("non monté ({})", p.mountpoint), Some("mount".into())));
            continue;
        }
        if let Some(md) = &p.md_dev {
            let real = std::fs::canonicalize(md).ok().and_then(|x| x.file_name().map(|n| n.to_string_lossy().to_string()));
            if let Some(n) = real {
                let deg = std::fs::read_to_string(format!("/sys/block/{n}/md/degraded")).unwrap_or_default();
                if deg.trim() != "0" && !deg.trim().is_empty() {
                    v.push(item("Stockage", &format!("RAID {}", p.name), "error", "dégradé : un disque manque ou est en panne, remplacez-le vite", None));
                    continue;
                }
            }
        }
        let out = cmd::run("df", &["--output=pcent", &p.mountpoint]).await.unwrap_or_default();
        let pct: u32 = out.lines().nth(1).unwrap_or("0").trim().trim_end_matches('%').parse().unwrap_or(0);
        v.push(item("Stockage", &format!("Volume {}", p.name), if pct >= 95 { "error" } else if pct >= 85 { "warn" } else { "ok" },
            format!("rempli à {pct} %"), None));
    }
    let out = cmd::run("df", &["--output=pcent", &st.cfg.data_root]).await.unwrap_or_default();
    let pct: u32 = out.lines().nth(1).unwrap_or("0").trim().trim_end_matches('%').parse().unwrap_or(0);
    v.push(item("Stockage", "Disque système (DATA)", if pct >= 95 { "error" } else if pct >= 85 { "warn" } else { "ok" }, format!("rempli à {pct} %"), None));
    let lsblk = cmd::run("lsblk", &["-dn", "-o", "NAME,TYPE"]).await.unwrap_or_default();
    for name in lsblk.lines().filter(|l| l.ends_with(" disk")).filter_map(|l| l.split_whitespace().next()) {
        if name.starts_with("zram") || name.starts_with("fd") || name.starts_with("sr") { continue; }
        let h = crate::hardware::disk_health(name).await;
        if h["passed"] == json!(false) {
            v.push(item("Stockage", &format!("Santé du disque {name}"), "error", "SMART signale une panne : sauvegardez et remplacez ce disque", None));
        } else if let Some(t) = h["temp"].as_i64() {
            if t >= 60 {
                v.push(item("Stockage", &format!("Température du disque {name}"), "warn", format!("{t} °C : vérifiez la ventilation"), None));
            }
        }
    }

    // --- sécurité et mises à jour
    let fw = cmd::try_run("nft", &["list", "table", "inet", "nasbyoni"]).await.0 == 0;
    v.push(item("Sécurité", "Pare-feu", if fw || dev { "ok" } else { "warn" }, if fw || dev { "actif" } else { "inactif" }, if fw || dev { None } else { Some("firewall".into()) }));
    let up = crate::update::last().lock().unwrap().clone().unwrap_or(json!({}));
    if up["available"] == true {
        v.push(item("Système", "Mises à jour", "warn", format!("la version {} est disponible", up["latest"].as_str().unwrap_or("?")), Some("update".into())));
    } else {
        v.push(item("Système", "Mises à jour", "ok", format!("nasbyoni {}", crate::system::os_version()), None));
    }
    v
}

async fn get_diag(_a: AdminUser, State(st): State<AppState>) -> Json<Value> {
    let items = run(&st).await;
    let errors = items.iter().filter(|i| i["status"] == "error").count();
    let warns = items.iter().filter(|i| i["status"] == "warn").count();
    Json(json!({ "items": items, "errors": errors, "warnings": warns, "at": crate::db::now() }))
}

#[derive(Deserialize)]
struct Fix {
    fix: String,
}

async fn post_fix(_a: AdminUser, State(st): State<AppState>, Json(f): Json<Fix>) -> ApiResult<Json<Value>> {
    let msg = match f.fix.as_str() {
        "network" => {
            cmd::run("/usr/lib/nasbyoni/nasbyoni-netcheck", &["--force"]).await?;
            "réseau réinitialisé en DHCP".to_string()
        }
        "ntp" => {
            let _ = cmd::run("timedatectl", &["set-ntp", "true"]).await;
            let _ = cmd::run("systemctl", &["restart", "systemd-timesyncd"]).await;
            "synchronisation de l'heure relancée".into()
        }
        "mount" => {
            crate::storage::apply_mounts(&st).await?;
            "volumes remontés".into()
        }
        "firewall" => {
            crate::firewall::apply(&st).await?;
            "pare-feu réactivé".into()
        }
        x if x.starts_with("start:") => {
            let unit = &x[6..];
            if !["docker", "libvirtd", "smbd", "nmbd", "nfs-server", "vsftpd", "ssh"].contains(&unit) {
                return Err(ApiError::bad("service inconnu"));
            }
            cmd::run("systemctl", &["enable", "--now", unit]).await?;
            format!("{unit} démarré")
        }
        _ => return Err(ApiError::bad("réparation inconnue")),
    };
    Ok(Json(json!({ "ok": true, "message": msg })))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/system/diagnostic", get(get_diag)).route("/system/diagnostic/fix", post(post_fix))
}
