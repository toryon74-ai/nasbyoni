//! Pare-feu de nasbyoni (nftables).
//!
//! Règle d'or : **tout ce qui n'est pas protégé par la connexion du NAS est fermé.**
//!   * ouverts : interface web (80) et passerelle des apps (8090), qui exigent une session ;
//!   * ouverts seulement s'ils sont activés : SMB, NFS, WebDAV, FTP/SFTP, SSH (chacun a ses mots de passe) ;
//!   * **fermés** : tous les ports des conteneurs Docker (publiés ou en mode « host ») et des VM.
//!     On y accède par la passerelle → 401 sans connexion. Un « petit malin » qui tape
//!     http://nas:8096 tombe sur un mur.
//!   * exceptions explicites (« accès direct ») : ajoutées par l'administrateur ou par une app
//!     qui en a besoin (DNS d'AdGuard, port UDP de WireGuard…), visibles et supprimables.
//!   * par défaut, même les ports ouverts ne sont joignables que depuis le réseau local / Tailscale.

use crate::{
    auth::AdminUser,
    cmd, db,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{delete, get},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const RULES_FILE: &str = "/etc/nasbyoni/firewall.nft";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rule {
    /// "51820" ou "30000-30100"
    pub port: String,
    /// tcp | udp
    pub proto: String,
    #[serde(default)]
    pub label: String,
    /// application qui a demandé l'ouverture (supprimée avec elle)
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Serialize, Clone)]
struct Core {
    port: String,
    proto: String,
    label: String,
}

fn valid_port(p: &str) -> bool {
    let parts: Vec<&str> = p.split('-').collect();
    if parts.len() > 2 {
        return false;
    }
    let nums: Vec<u32> = parts.iter().filter_map(|x| x.trim().parse().ok()).collect();
    nums.len() == parts.len() && nums.iter().all(|n| *n >= 1 && *n <= 65535) && (nums.len() == 1 || nums[0] < nums[1])
}

pub fn load_rules(st: &AppState) -> Vec<Rule> {
    db::get_setting(&st.db(), "fw_rules").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_rules(st: &AppState, r: &[Rule]) -> ApiResult<()> {
    db::set_setting(&st.db(), "fw_rules", &serde_json::to_string(r)?)?;
    Ok(())
}

fn flag(st: &AppState, k: &str, default: bool) -> bool {
    db::get_setting(&st.db(), k).map(|v| v == "1").unwrap_or(default)
}

/// Ports des services du NAS actuellement utilisés.
async fn core_ports(st: &AppState) -> Vec<Core> {
    let gw = st.cfg.gateway_listen.rsplit(':').next().unwrap_or("8090").to_string();
    let web = st.cfg.listen.rsplit(':').next().unwrap_or("80").to_string();
    let mut v = vec![
        Core { port: web, proto: "tcp".into(), label: "Interface web (connexion obligatoire)".into() },
        Core { port: gw, proto: "tcp".into(), label: "Passerelle des apps (connexion obligatoire)".into() },
        Core { port: "5353".into(), proto: "udp".into(), label: "Découverte réseau (nasbyoni.local)".into() },
    ];
    let shares = crate::shares::load(st);
    let any = |f: fn(&crate::shares::Share) -> bool| shares.iter().any(f);
    if any(|s| s.smb) {
        for (p, pr) in [("445", "tcp"), ("139", "tcp"), ("137-138", "udp"), ("3702", "udp"), ("5357", "tcp")] {
            v.push(Core { port: p.into(), proto: pr.into(), label: "Partage SMB (mot de passe du NAS)".into() });
        }
    }
    if any(|s| s.nfs) {
        for (p, pr) in [("2049", "tcp"), ("2049", "udp"), ("111", "tcp"), ("111", "udp"), ("20048", "tcp"), ("20048", "udp")] {
            v.push(Core { port: p.into(), proto: pr.into(), label: "Partage NFS (clients autorisés)".into() });
        }
    }
    if any(|s| s.webdav) {
        v.push(Core { port: "5005".into(), proto: "tcp".into(), label: "WebDAV (mot de passe du NAS)".into() });
    }
    if any(|s| s.ftp) {
        v.push(Core { port: "21".into(), proto: "tcp".into(), label: "FTP (mot de passe du NAS)".into() });
        v.push(Core { port: "30000-30100".into(), proto: "tcp".into(), label: "FTP passif".into() });
    }
    if any(|s| s.ftp) || crate::system::service_active("ssh").await {
        v.push(Core { port: "22".into(), proto: "tcp".into(), label: "SSH / SFTP (mot de passe du NAS)".into() });
    }
    v
}

/// Ensemble de ports nftables : les plages qui se chevauchent sont fusionnées
/// (nft refuse les intervalles en conflit).
fn set_of(items: &[String]) -> String {
    let mut iv: Vec<(u32, u32)> = items
        .iter()
        .filter_map(|p| {
            let (a, b) = p.split_once('-').unwrap_or((p, p));
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
        .collect();
    iv.sort();
    let mut merged: Vec<(u32, u32)> = vec![];
    for (a, b) in iv {
        match merged.last_mut() {
            Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let parts: Vec<String> = merged.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect();
    format!("{{ {} }}", parts.join(", "))
}

/// Construit le jeu de règles nftables.
pub async fn ruleset(st: &AppState) -> String {
    let lan_only = flag(st, "fw_lan_only", true);
    let core = core_ports(st).await;
    let rules = load_rules(st);
    let pick = |proto: &str, with_core: bool| -> Vec<String> {
        let mut v: Vec<String> = rules.iter().filter(|r| r.proto == proto && valid_port(&r.port)).map(|r| r.port.clone()).collect();
        if with_core {
            v.extend(core.iter().filter(|c| c.proto == proto).map(|c| c.port.clone()));
        }
        v
    };
    let in_tcp = pick("tcp", true);
    let in_udp = pick("udp", true);
    let fw_tcp = pick("tcp", false);
    let fw_udp = pick("udp", false);

    let mut r = String::from(
        "# Généré par nasbyoni — modifiez-le depuis l'interface (Réseau › Pare-feu)\n\
         table inet nasbyoni\ndelete table inet nasbyoni\n\
         table inet nasbyoni {\n\
         \tset lan4 { type ipv4_addr; flags interval; elements = { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 100.64.0.0/10, 169.254.0.0/16 } }\n\
         \tset lan6 { type ipv6_addr; flags interval; elements = { fc00::/7, fe80::/10 } }\n\n\
         \tchain input {\n\t\ttype filter hook input priority filter; policy drop;\n\
         \t\tiif \"lo\" accept\n\t\tct state established,related accept\n\t\tct state invalid drop\n\
         \t\t# réseaux internes du NAS (Docker, VM en NAT)\n\
         \t\tiifname \"docker0\" accept\n\t\tiifname \"br-*\" accept\n\t\tiifname \"virbr*\" accept\n\
         \t\tmeta l4proto { icmp, ipv6-icmp } accept\n\t\tudp dport { 68, 546 } accept\n",
    );
    if lan_only {
        r += "\t\t# accès réservé au réseau local et à Tailscale\n\t\tip saddr != @lan4 drop\n\t\tip6 saddr != @lan6 drop\n";
    }
    if !in_tcp.is_empty() {
        r += &format!("\t\ttcp dport {} accept\n", set_of(&in_tcp));
    }
    if !in_udp.is_empty() {
        r += &format!("\t\tudp dport {} accept\n", set_of(&in_udp));
    }
    r += "\t\tlimit rate 6/minute log prefix \"nasbyoni-fw: \" level info\n\t}\n\n";
    r += "\tchain forward {\n\t\ttype filter hook forward priority filter; policy accept;\n\
           \t\t# connexions qui entrent vers un conteneur Docker\n\
           \t\toifname \"docker0\" jump to_apps\n\t\toifname \"br-*\" jump to_apps\n\t}\n\n";
    r += "\tchain to_apps {\n\t\tiifname \"docker0\" return\n\t\tiifname \"br-*\" return\n\t\tct state established,related return\n";
    if lan_only {
        r += "\t\tip saddr != @lan4 drop\n\t\tip6 saddr != @lan6 drop\n";
    }
    if !fw_tcp.is_empty() {
        r += &format!("\t\tmeta l4proto tcp ct original proto-dst {} return\n", set_of(&fw_tcp));
    }
    if !fw_udp.is_empty() {
        r += &format!("\t\tmeta l4proto udp ct original proto-dst {} return\n", set_of(&fw_udp));
    }
    r += "\t\tlimit rate 6/minute log prefix \"nasbyoni-fw-app: \" level info\n\t\tdrop\n\t}\n}\n";
    r
}

pub async fn apply(st: &AppState) -> anyhow::Result<()> {
    if st.cfg.dev_mode {
        return Ok(());
    }
    if !flag(st, "fw_enabled", true) {
        let _ = std::fs::write(RULES_FILE, "table inet nasbyoni\ndelete table inet nasbyoni\n");
        let _ = cmd::run("nft", &["delete", "table", "inet", "nasbyoni"]).await;
        return Ok(());
    }
    let rs = ruleset(st).await;
    std::fs::create_dir_all("/etc/nasbyoni")?;
    let tmp = format!("{RULES_FILE}.new");
    std::fs::write(&tmp, &rs)?;
    // vérification avant application : une erreur ne doit jamais laisser le NAS ouvert ni bloqué
    cmd::run("nft", &["-c", "-f", &tmp]).await?;
    cmd::run("nft", &["-f", &tmp]).await?;
    std::fs::rename(&tmp, RULES_FILE)?;
    Ok(())
}

// ---------------------------------------------------------------- règles demandées par les apps

/// x-nasbyoni: { direct_ports: ["51820/udp", "53/tcp", "53/udp"] }
pub fn app_direct_ports(compose: &str) -> Vec<Rule> {
    let doc: serde_yaml::Value = serde_yaml::from_str(compose).unwrap_or(serde_yaml::Value::Null);
    let list = doc.get("x-nasbyoni").and_then(|x| x.get("direct_ports")).and_then(|x| x.as_sequence()).cloned().unwrap_or_default();
    list.iter()
        .filter_map(|v| v.as_str())
        .filter_map(|s| {
            let (p, proto) = s.split_once('/').unwrap_or((s, "tcp"));
            (valid_port(p) && (proto == "tcp" || proto == "udp")).then(|| Rule { port: p.into(), proto: proto.into(), label: String::new(), app: None })
        })
        .collect()
}

pub async fn add_app_rules(st: &AppState, app: &str, title: &str, rules: Vec<Rule>) {
    if rules.is_empty() {
        return;
    }
    let mut all = load_rules(st);
    all.retain(|r| r.app.as_deref() != Some(app));
    for mut r in rules {
        r.app = Some(app.into());
        r.label = format!("{title} (accès direct demandé par l'app)");
        all.push(r);
    }
    let _ = save_rules(st, &all);
    let _ = apply(st).await;
}

pub async fn remove_app_rules(st: &AppState, app: &str) {
    let mut all = load_rules(st);
    let n = all.len();
    all.retain(|r| r.app.as_deref() != Some(app));
    if all.len() != n {
        let _ = save_rules(st, &all);
        let _ = apply(st).await;
    }
}

// ---------------------------------------------------------------- API

async fn get_fw(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let active = cmd::try_run("nft", &["list", "table", "inet", "nasbyoni"]).await.0 == 0;
    let log = cmd::run("journalctl", &["-k", "-n", "40", "--no-pager", "-o", "short-iso", "--grep", "nasbyoni-fw"]).await.unwrap_or_default();
    Ok(Json(json!({
        "enabled": flag(&st, "fw_enabled", true),
        "lan_only": flag(&st, "fw_lan_only", true),
        "active": active,
        "core": core_ports(&st).await,
        "rules": load_rules(&st),
        "blocked_log": log,
    })))
}

#[derive(Deserialize)]
struct Settings {
    enabled: Option<bool>,
    lan_only: Option<bool>,
}

async fn put_fw(_a: AdminUser, State(st): State<AppState>, Json(s): Json<Settings>) -> ApiResult<Json<Value>> {
    {
        let db = st.db();
        if let Some(e) = s.enabled {
            db::set_setting(&db, "fw_enabled", if e { "1" } else { "0" })?;
        }
        if let Some(l) = s.lan_only {
            db::set_setting(&db, "fw_lan_only", if l { "1" } else { "0" })?;
        }
    }
    apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn add_rule(_a: AdminUser, State(st): State<AppState>, Json(mut r): Json<Rule>) -> ApiResult<Json<Value>> {
    r.port = r.port.trim().replace(' ', "");
    if !valid_port(&r.port) {
        return Err(ApiError::bad("port invalide (ex. 32400 ou 30000-30100)"));
    }
    if r.proto != "tcp" && r.proto != "udp" {
        return Err(ApiError::bad("protocole tcp ou udp"));
    }
    r.label = r.label.chars().filter(|c| !c.is_control()).take(80).collect();
    r.app = None;
    let mut all = load_rules(&st);
    if all.iter().any(|x| x.port == r.port && x.proto == r.proto) {
        return Err(ApiError::bad("ce port est déjà ouvert"));
    }
    all.push(r);
    save_rules(&st, &all)?;
    apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn del_rule(_a: AdminUser, State(st): State<AppState>, Path(i): Path<usize>) -> ApiResult<Json<Value>> {
    let mut all = load_rules(&st);
    if i >= all.len() {
        return Err(ApiError::not_found("règle introuvable"));
    }
    all.remove(i);
    save_rules(&st, &all)?;
    apply(&st).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn preview(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "ruleset": ruleset(&st).await })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/firewall", get(get_fw).put(put_fw))
        .route("/firewall/rules", axum::routing::post(add_rule))
        .route("/firewall/rules/:i", delete(del_rule))
        .route("/firewall/preview", get(preview))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ports() {
        assert!(valid_port("80"));
        assert!(valid_port("30000-30100"));
        assert!(!valid_port("0"));
        assert!(!valid_port("100-10"));
        assert!(!valid_port("80; drop"));
        assert_eq!(set_of(&["30000-30100".into(), "30050".into(), "21".into(), "22".into(), "21".into()]), "{ 21-22, 30000-30100 }");
        let r = app_direct_ports("x-nasbyoni:\n  direct_ports: [\"51820/udp\", \"53/tcp\", \"bad/xx\"]\n");
        assert_eq!(r.len(), 2);
    }
}
