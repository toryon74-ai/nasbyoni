//! Réseau de l'hôte (NetworkManager) : interfaces, IP fixe / DHCP, DNS, test de connexion.
//! Le NAS crée un pont « br0 » au premier démarrage : les VM en mode « pont » y sont branchées.

use crate::{
    auth::AdminUser,
    cmd,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::Path,
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::Ipv4Addr;

fn virtual_iface(n: &str) -> bool {
    n == "lo" || n.starts_with("docker") || n.starts_with("veth") || n.starts_with("virbr") || n.starts_with("vnet")
        || n.starts_with("br-") || n.starts_with("tap") || n.starts_with("tailscale") || n.starts_with("zt")
}

pub async fn primary_ips() -> Vec<String> {
    let out = cmd::run("ip", &["-j", "-4", "addr"]).await.unwrap_or_default();
    let v: Value = serde_json::from_str(&out).unwrap_or(json!([]));
    let mut ips = vec![];
    for i in v.as_array().cloned().unwrap_or_default() {
        let name = i["ifname"].as_str().unwrap_or("");
        if virtual_iface(name) {
            continue;
        }
        for a in i["addr_info"].as_array().cloned().unwrap_or_default() {
            if let Some(ip) = a["local"].as_str() {
                ips.push(ip.to_string());
            }
        }
    }
    ips
}

async fn interfaces(_a: AdminUser) -> ApiResult<Json<Value>> {
    let out = cmd::run("ip", &["-j", "addr"]).await.unwrap_or_else(|_| "[]".into());
    let links: Value = serde_json::from_str(&out).unwrap_or(json!([]));
    let mut ifaces = vec![];
    for i in links.as_array().cloned().unwrap_or_default() {
        let name = i["ifname"].as_str().unwrap_or("").to_string();
        if name == "lo" || name.starts_with("veth") || name.starts_with("vnet") {
            continue;
        }
        let speed = std::fs::read_to_string(format!("/sys/class/net/{name}/speed")).ok().and_then(|s| s.trim().parse::<i64>().ok()).filter(|s| *s > 0);
        let addrs: Vec<Value> = i["addr_info"].as_array().cloned().unwrap_or_default().into_iter()
            .map(|a| json!({ "family": a["family"], "address": a["local"], "prefix": a["prefixlen"] })).collect();
        ifaces.push(json!({
            "name": name, "mac": i["address"], "state": i["operstate"], "mtu": i["mtu"],
            "master": i["master"], "speed_mbps": speed, "addresses": addrs, "virtual": virtual_iface(&name),
        }));
    }
    // connexions NetworkManager
    let mut cons = vec![];
    let list = cmd::run("nmcli", &["-t", "-f", "NAME,UUID,TYPE,DEVICE,STATE", "con", "show"]).await.unwrap_or_default();
    for l in list.lines() {
        let c: Vec<&str> = l.split(':').collect();
        if c.len() < 5 || c[2].contains("loopback") {
            continue;
        }
        let det = cmd::run("nmcli", &["-t", "-g", "ipv4.method,ipv4.addresses,ipv4.gateway,ipv4.dns", "con", "show", c[1]]).await.unwrap_or_default();
        let d: Vec<&str> = det.lines().collect();
        cons.push(json!({
            "name": c[0], "uuid": c[1], "type": c[2], "device": c[3], "state": c[4],
            "method": d.first().unwrap_or(&""), "addresses": d.get(1).unwrap_or(&""),
            "gateway": d.get(2).unwrap_or(&""), "dns": d.get(3).unwrap_or(&""),
        }));
    }
    let routes = cmd::run("ip", &["-j", "route"]).await.unwrap_or_else(|_| "[]".into());
    let resolv = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let dns: Vec<&str> = resolv.lines().filter_map(|l| l.strip_prefix("nameserver ")).collect();
    Ok(Json(json!({
        "interfaces": ifaces, "connections": cons,
        "routes": serde_json::from_str::<Value>(&routes).unwrap_or(json!([])), "dns": dns,
    })))
}

#[derive(Deserialize)]
struct ConEdit {
    method: String, // auto | manual
    #[serde(default)]
    address: String, // 192.168.1.20/24
    #[serde(default)]
    gateway: String,
    #[serde(default)]
    dns: String,
}

async fn edit_connection(_a: AdminUser, Path(uuid): Path<String>, Json(e): Json<ConEdit>) -> ApiResult<Json<Value>> {
    if !uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(ApiError::bad("connexion invalide"));
    }
    let mut args: Vec<String> = vec!["con".into(), "mod".into(), uuid.clone()];
    if e.method == "auto" {
        args.extend(["ipv4.method".into(), "auto".into(), "ipv4.addresses".into(), "".into(), "ipv4.gateway".into(), "".into()]);
        args.extend(["ipv4.dns".into(), e.dns.replace(',', " ")]);
    } else if e.method == "manual" {
        let (ip, pfx) = e.address.split_once('/').ok_or_else(|| ApiError::bad("format attendu : 192.168.1.20/24"))?;
        ip.parse::<Ipv4Addr>().map_err(|_| ApiError::bad("adresse IP invalide"))?;
        let p: u8 = pfx.parse().map_err(|_| ApiError::bad("préfixe invalide"))?;
        if p > 32 { return Err(ApiError::bad("préfixe invalide")); }
        if !e.gateway.is_empty() { e.gateway.parse::<Ipv4Addr>().map_err(|_| ApiError::bad("passerelle invalide"))?; }
        for d in e.dns.split([',', ' ']).filter(|d| !d.is_empty()) {
            d.parse::<Ipv4Addr>().map_err(|_| ApiError::bad(format!("DNS invalide : {d}")))?;
        }
        args.extend([
            "ipv4.method".into(), "manual".into(), "ipv4.addresses".into(), e.address.clone(),
            "ipv4.gateway".into(), e.gateway.clone(), "ipv4.dns".into(), e.dns.replace(',', " "),
        ]);
    } else {
        return Err(ApiError::bad("méthode inconnue"));
    }
    cmd::run_owned("nmcli", &args).await?;
    // on répond avant de relancer la connexion (sinon la page perd la connexion)
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let _ = cmd::run("nmcli", &["con", "up", &uuid]).await;
    });
    Ok(Json(json!({ "ok": true, "message": "Nouvelle configuration appliquée dans 2 secondes. Si l'adresse change, reconnectez-vous à la nouvelle IP." })))
}

#[derive(Deserialize)]
struct Ping {
    host: String,
}

async fn ping(_a: AdminUser, Json(p): Json<Ping>) -> ApiResult<Json<Value>> {
    if !p.host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c)) || p.host.starts_with('-') {
        return Err(ApiError::bad("hôte invalide"));
    }
    let (_, out, err) = cmd::try_run("ping", &["-c", "4", "-W", "2", &p.host]).await;
    Ok(Json(json!({ "text": format!("{out}{err}") })))
}

/// Ponts de l'hôte utilisables par les VM (br0 + ceux créés dans Réseau), sans ceux de Docker / libvirt.
pub fn host_bridges() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("/sys/class/net")
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| std::path::Path::new(&format!("/sys/class/net/{n}/bridge")).exists())
            .filter(|n| !n.starts_with("docker") && !n.starts_with("br-") && !n.starts_with("virbr"))
            .collect())
        .unwrap_or_default();
    if v.is_empty() {
        v.push("br0".into());
    }
    v.sort();
    v
}

pub fn bridge_ports(b: &str) -> Vec<String> {
    std::fs::read_dir(format!("/sys/class/net/{b}/brif"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| !n.starts_with("vnet") && !n.starts_with("veth")).collect())
        .unwrap_or_default()
}

fn valid_ifname(n: &str) -> bool {
    !n.is_empty() && n.len() <= 15 && !n.starts_with('-') && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

#[derive(Deserialize)]
struct NewCon {
    /// ethernet | bond | bridge | vlan
    kind: String,
    /// nom de l'interface créée (bond0, br1, eth0.20) ; pour ethernet : la carte
    ifname: String,
    /// cartes membres (agrégat, pont)
    #[serde(default)]
    ports: Vec<String>,
    /// agrégat : balance-alb (sans réglage du switch) | 802.3ad (LACP) | active-backup | balance-rr
    #[serde(default)]
    bond_mode: String,
    /// VLAN : carte parente + numéro
    #[serde(default)]
    parent: String,
    #[serde(default)]
    vlan_id: u16,
    #[serde(default = "auto_m")]
    method: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    gateway: String,
    #[serde(default)]
    dns: String,
    #[serde(default)]
    mtu: Option<u32>,
}
fn auto_m() -> String { "auto".into() }

fn ip_args(c: &NewCon) -> ApiResult<Vec<String>> {
    let mut a: Vec<String> = vec![];
    match c.method.as_str() {
        "auto" => a.extend(["ipv4.method".into(), "auto".into()]),
        "disabled" => a.extend(["ipv4.method".into(), "disabled".into(), "ipv6.method".into(), "disabled".into()]),
        "manual" => {
            let (ip, pfx) = c.address.split_once('/').ok_or_else(|| ApiError::bad("format attendu : 192.168.1.20/24"))?;
            ip.parse::<Ipv4Addr>().map_err(|_| ApiError::bad("adresse IP invalide"))?;
            if pfx.parse::<u8>().map(|p| p > 32).unwrap_or(true) { return Err(ApiError::bad("préfixe invalide")); }
            if !c.gateway.is_empty() { c.gateway.parse::<Ipv4Addr>().map_err(|_| ApiError::bad("passerelle invalide"))?; }
            for d in c.dns.split([',', ' ']).filter(|d| !d.is_empty()) {
                d.parse::<Ipv4Addr>().map_err(|_| ApiError::bad(format!("DNS invalide : {d}")))?;
            }
            a.extend(["ipv4.method".into(), "manual".into(), "ipv4.addresses".into(), c.address.clone()]);
            if !c.gateway.is_empty() { a.extend(["ipv4.gateway".into(), c.gateway.clone()]); }
            if !c.dns.is_empty() { a.extend(["ipv4.dns".into(), c.dns.replace(',', " ")]); }
        }
        _ => return Err(ApiError::bad("méthode inconnue")),
    }
    if let Some(m) = c.mtu {
        if !(576..=9216).contains(&m) { return Err(ApiError::bad("MTU entre 576 et 9216")); }
    }
    Ok(a)
}

/// Les connexions qui utilisent déjà une carte (pour la libérer avant de l'agréger / ponter).
async fn cons_on(dev: &str) -> Vec<String> {
    let list = cmd::run("nmcli", &["-t", "-f", "UUID,DEVICE,TYPE", "con", "show"]).await.unwrap_or_default();
    let mut v = vec![];
    for l in list.lines() {
        let c: Vec<&str> = l.split(':').collect();
        if c.len() >= 3 && c[1] == dev { v.push(c[0].to_string()); continue; }
        // connexions inactives liées à cette carte
        if c.len() >= 3 && c[1].is_empty() {
            let ifn = cmd::run("nmcli", &["-t", "-g", "connection.interface-name", "con", "show", c[0]]).await.unwrap_or_default();
            if ifn.trim() == dev { v.push(c[0].to_string()); }
        }
    }
    v
}

async fn create_connection(_a: AdminUser, Json(c): Json<NewCon>) -> ApiResult<Json<Value>> {
    if !valid_ifname(&c.ifname) || c.ports.iter().any(|p| !valid_ifname(p)) || (!c.parent.is_empty() && !valid_ifname(&c.parent)) {
        return Err(ApiError::bad("nom d'interface invalide"));
    }
    let ip = ip_args(&c)?;
    let mtu: Vec<String> = c.mtu.map(|m| vec!["802-3-ethernet.mtu".to_string(), m.to_string()]).unwrap_or_default();
    let name = c.ifname.clone();
    let mut script: Vec<Vec<String>> = vec![];
    match c.kind.as_str() {
        "ethernet" => {
            for u in cons_on(&c.ifname).await { script.push(vec!["con".into(), "delete".into(), u]); }
            let mut a: Vec<String> = vec!["con".into(), "add".into(), "type".into(), "ethernet".into(), "ifname".into(), name.clone(), "con-name".into(), format!("lan-{name}"), "connection.autoconnect".into(), "yes".into()];
            a.extend(ip); a.extend(mtu);
            script.push(a);
            script.push(vec!["con".into(), "up".into(), format!("lan-{name}")]);
        }
        "bond" | "bridge" => {
            if c.ports.is_empty() && c.kind == "bond" {
                return Err(ApiError::bad("choisissez au moins 2 cartes pour un agrégat"));
            }
            let mut a: Vec<String> = vec!["con".into(), "add".into(), "type".into(), c.kind.clone(), "ifname".into(), name.clone(), "con-name".into(), name.clone(), "connection.autoconnect".into(), "yes".into()];
            if c.kind == "bond" {
                let m = if c.bond_mode.is_empty() { "balance-alb" } else { c.bond_mode.as_str() };
                if !["balance-alb", "802.3ad", "active-backup", "balance-rr", "balance-tlb", "balance-xor"].contains(&m) {
                    return Err(ApiError::bad("mode d'agrégat inconnu"));
                }
                a.extend(["bond.options".into(), format!("mode={m},miimon=100")]);
            } else {
                a.extend(["bridge.stp".into(), "no".into()]);
            }
            a.extend(ip);
            script.push(a);
            for p in &c.ports {
                for u in cons_on(p).await { script.push(vec!["con".into(), "delete".into(), u]); }
                let slave = if c.kind == "bond" { "bond-slave" } else { "bridge-slave" };
                let mut s = vec!["con".into(), "add".into(), "type".into(), slave.to_string(), "ifname".into(), p.clone(), "master".into(), name.clone(), "con-name".into(), format!("{name}-{p}"), "connection.autoconnect".into(), "yes".into()];
                s.extend(mtu.clone());
                script.push(s);
            }
            script.push(vec!["con".into(), "up".into(), name.clone()]);
        }
        "vlan" => {
            if c.parent.is_empty() || c.vlan_id == 0 || c.vlan_id > 4094 {
                return Err(ApiError::bad("carte parente et numéro de VLAN (1-4094) requis"));
            }
            let mut a: Vec<String> = vec!["con".into(), "add".into(), "type".into(), "vlan".into(), "ifname".into(), name.clone(), "con-name".into(), name.clone(),
                "dev".into(), c.parent.clone(), "id".into(), c.vlan_id.to_string(), "connection.autoconnect".into(), "yes".into()];
            a.extend(ip);
            script.push(a);
        }
        _ => return Err(ApiError::bad("type inconnu")),
    }
    // exécuté après la réponse : la page peut perdre la connexion si la carte utilisée change
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        for a in script {
            if let Err(e) = cmd::run_owned("nmcli", &a).await {
                tracing::warn!("réseau : nmcli {} : {e:#}", a.join(" "));
            }
        }
    });
    Ok(Json(json!({ "ok": true, "message": "Configuration en cours d'application. Si l'adresse du NAS change, reconnectez-vous à la nouvelle IP." })))
}

fn valid_uuid(u: &str) -> ApiResult<()> {
    if u.is_empty() || !u.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(ApiError::bad("connexion invalide"));
    }
    Ok(())
}

async fn delete_connection(_a: AdminUser, Path(uuid): Path<String>) -> ApiResult<Json<Value>> {
    valid_uuid(&uuid)?;
    // supprime aussi les membres d'un agrégat / pont
    let name = cmd::run("nmcli", &["-t", "-g", "connection.interface-name,connection.type", "con", "show", &uuid]).await.unwrap_or_default();
    let mut l = name.lines();
    let (ifn, ty) = (l.next().unwrap_or("").to_string(), l.next().unwrap_or("").to_string());
    if ifn == "br0" {
        return Err(ApiError::bad("br0 est le pont principal du NAS : modifiez-le plutôt que de le supprimer"));
    }
    let mut members = vec![];
    if ty == "bond" || ty == "bridge" {
        let all = cmd::run("nmcli", &["-t", "-f", "UUID", "con", "show"]).await.unwrap_or_default();
        for u in all.lines() {
            let m = cmd::run("nmcli", &["-t", "-g", "connection.master,connection.interface-name", "con", "show", u]).await.unwrap_or_default();
            let ml: Vec<&str> = m.lines().collect();
            if ml.first() == Some(&ifn.as_str()) {
                members.push((u.to_string(), ml.get(1).unwrap_or(&"").to_string()));
            }
        }
    }
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let _ = cmd::run("nmcli", &["con", "delete", &uuid]).await;
        for (u, dev) in members {
            let _ = cmd::run("nmcli", &["con", "delete", &u]).await;
            // la carte libérée repasse en DHCP simple
            if !dev.is_empty() {
                let _ = cmd::run("nmcli", &["con", "add", "type", "ethernet", "ifname", &dev, "con-name", &format!("lan-{dev}"), "ipv4.method", "auto", "ipv4.may-fail", "yes", "connection.autoconnect", "yes"]).await;
            }
        }
    });
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UpDown {
    up: bool,
}

async fn updown(_a: AdminUser, Path(uuid): Path<String>, Json(u): Json<UpDown>) -> ApiResult<Json<Value>> {
    valid_uuid(&uuid)?;
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let _ = cmd::run("nmcli", &["con", if u.up { "up" } else { "down" }, &uuid]).await;
    });
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/network", get(interfaces))
        .route("/network/connections", post(create_connection))
        .route("/network/connections/:uuid", put(edit_connection).delete(delete_connection))
        .route("/network/connections/:uuid/state", post(updown))
        .route("/network/ping", post(ping))
}
