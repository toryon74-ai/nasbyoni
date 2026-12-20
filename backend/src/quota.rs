//! Quotas d'espace : par utilisateur (sur chaque volume) et par dossier partagé.
//! ext4 (quota + project) et XFS (uquota + pquota). Les volumes Btrfs / fusion n'ont pas de quotas.

use crate::{
    auth::AdminUser,
    cmd,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    extract::{Query, State},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Volume capable de quotas : (nom, point de montage, système de fichiers, activé)
async fn volumes(st: &AppState) -> Vec<(String, String, String, bool)> {
    let mut v = vec![];
    let opts = cmd::run("findmnt", &["-no", "OPTIONS", &st.cfg.data_root]).await.unwrap_or_default();
    let fs = cmd::run("findmnt", &["-no", "FSTYPE", &st.cfg.data_root]).await.unwrap_or_default().trim().to_string();
    v.push(("DATA".into(), st.cfg.data_root.clone(), fs, opts.contains("quota")));
    for p in crate::storage::load_pools(st) {
        if p.fs == "ext4" || p.fs == "xfs" {
            if p.kind != "merge" {
                v.push((p.name.clone(), p.mountpoint.clone(), p.fs.clone(), p.quota));
            }
        }
    }
    v
}

fn project_id(share: &str) -> u32 {
    // identifiant stable dérivé du nom (FNV-1a)
    let mut h: u32 = 2166136261;
    for b in share.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    10000 + h % 50000
}

fn parse_report(out: &str, xfs: bool) -> HashMap<String, (u64, u64)> {
    // nom → (utilisé, limite dure) en octets
    let mut m = HashMap::new();
    for l in out.lines() {
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() < 4 || l.starts_with('*') || l.starts_with("User") || l.starts_with("Project") || l.starts_with('-') || l.contains("Block") {
            continue;
        }
        let (used, hard) = if xfs { (c[1], c[3]) } else { (c[2], c[4]) };
        if let (Ok(u), Ok(h)) = (used.trim_end_matches('*').parse::<u64>(), hard.parse::<u64>()) {
            m.insert(c[0].trim_start_matches('#').to_string(), (u * 1024, h * 1024));
        }
    }
    m
}

async fn report(mount: &str, fs: &str, kind: char) -> HashMap<String, (u64, u64)> {
    if fs == "xfs" {
        let flag = if kind == 'u' { "-u" } else { "-p" };
        let extra = if kind == 'u' { "" } else { " -n" };
        let out = cmd::run("xfs_quota", &["-x", "-c", &format!("report {flag} -b -N{extra}"), mount]).await.unwrap_or_default();
        parse_report(&out, true)
    } else {
        let flag = if kind == 'u' { "-u" } else { "-P" };
        let out = cmd::run("repquota", &[flag, mount]).await.unwrap_or_default();
        parse_report(&out, false)
    }
}

#[derive(Deserialize)]
struct VolQ {
    volume: Option<String>,
}

async fn get_quotas(_a: AdminUser, State(st): State<AppState>, Query(q): Query<VolQ>) -> ApiResult<Json<Value>> {
    let vols = volumes(&st).await;
    let list: Vec<Value> = vols.iter().map(|(n, m, f, e)| json!({ "name": n, "mountpoint": m, "fs": f, "enabled": e })).collect();
    let Some((name, mount, fs, enabled)) = vols.iter().find(|v| Some(&v.0) == q.volume.as_ref()).or_else(|| vols.first()).cloned() else {
        return Ok(Json(json!({ "volumes": list })));
    };
    let users: Vec<String> = {
        let db = st.db();
        let mut s = db.prepare("SELECT username FROM users ORDER BY username")?;
        let it = s.query_map([], |r| r.get::<_, String>(0))?;
        it.filter_map(|x| x.ok()).collect()
    };
    let (ur, pr) = if enabled && !st.cfg.dev_mode { (report(&mount, &fs, 'u').await, report(&mount, &fs, 'p').await) } else { Default::default() };
    let urows: Vec<Value> = users.iter().map(|u| {
        let (used, limit) = ur.get(u).copied().unwrap_or((0, 0));
        json!({ "username": u, "used": used, "limit": limit })
    }).collect();
    let srows: Vec<Value> = crate::shares::load(&st).into_iter().filter(|s| s.path.starts_with(&mount) && best_volume(&vols, &s.path).map(|v| v.1 == mount).unwrap_or(false)).map(|s| {
        let id = project_id(&s.name);
        let (used, limit) = pr.get(&id.to_string()).copied().unwrap_or((0, 0));
        json!({ "name": s.name, "path": s.path, "used": used, "limit": limit, "project": id })
    }).collect();
    Ok(Json(json!({ "volumes": list, "volume": name, "enabled": enabled, "fs": fs, "users": urows, "shares": srows })))
}

fn best_volume<'a>(vols: &'a [(String, String, String, bool)], path: &str) -> Option<&'a (String, String, String, bool)> {
    vols.iter().filter(|v| path.starts_with(&v.1)).max_by_key(|v| v.1.len())
}

#[derive(Deserialize)]
struct UserQuota {
    volume: String,
    username: String,
    /// 0 = illimité
    limit_bytes: u64,
}

async fn set_user(_a: AdminUser, State(st): State<AppState>, Json(r): Json<UserQuota>) -> ApiResult<Json<Value>> {
    let vols = volumes(&st).await;
    let (_, mount, fs, enabled) = vols.iter().find(|v| v.0 == r.volume).cloned().ok_or_else(|| ApiError::not_found("volume inconnu"))?;
    if !enabled {
        return Err(ApiError::bad("les quotas ne sont pas activés sur ce volume"));
    }
    let exists: bool = st.db().query_row("SELECT 1 FROM users WHERE username=?1", [&r.username], |_| Ok(())).is_ok();
    if !exists {
        return Err(ApiError::bad("utilisateur inconnu"));
    }
    let kb = (r.limit_bytes / 1024).to_string();
    if fs == "xfs" {
        cmd::run("xfs_quota", &["-x", "-c", &format!("limit -u bhard={kb}k {}", r.username), &mount]).await?;
    } else {
        cmd::run("setquota", &["-u", &r.username, "0", &kb, "0", "0", &mount]).await?;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ShareQuota {
    share: String,
    limit_bytes: u64,
}

async fn set_share(_a: AdminUser, State(st): State<AppState>, Json(r): Json<ShareQuota>) -> ApiResult<Json<Value>> {
    let share = crate::shares::load(&st).into_iter().find(|s| s.name == r.share).ok_or_else(|| ApiError::not_found("partage inconnu"))?;
    let vols = volumes(&st).await;
    let (_, mount, fs, enabled) = best_volume(&vols, &share.path).cloned().ok_or_else(|| ApiError::bad("volume introuvable pour ce partage"))?;
    if !enabled {
        return Err(ApiError::bad("les quotas ne sont pas activés sur le volume de ce partage"));
    }
    let id = project_id(&share.name).to_string();
    let kb = (r.limit_bytes / 1024).to_string();
    if fs == "xfs" {
        cmd::run("xfs_quota", &["-x", "-c", &format!("project -s -p {} {id}", share.path), &mount]).await?;
        cmd::run("xfs_quota", &["-x", "-c", &format!("limit -p bhard={kb}k {id}"), &mount]).await?;
    } else {
        // marque le dossier (et ce qu'il contient) avec l'identifiant de projet ; +P = hérité par les nouveaux fichiers
        cmd::run("find", &[&share.path, "-xdev", "-exec", "chattr", "-p", &id, "{}", "+"]).await?;
        cmd::run("find", &[&share.path, "-xdev", "-type", "d", "-exec", "chattr", "+P", "{}", "+"]).await?;
        cmd::run("setquota", &["-P", &id, "0", &kb, "0", "0", &mount]).await?;
    }
    st.db().execute("UPDATE shares SET quota_bytes=?1 WHERE name=?2", rusqlite::params![r.limit_bytes as i64, share.name])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Enable {
    volume: String,
}

/// Active les quotas sur un volume ext4 créé sans (démontage bref).
async fn enable(_a: AdminUser, State(st): State<AppState>, Json(e): Json<Enable>) -> ApiResult<Json<Value>> {
    let p = crate::storage::load_pools(&st).into_iter().find(|p| p.name == e.volume).ok_or_else(|| ApiError::bad("seuls les volumes de données peuvent être convertis ici"))?;
    if p.fs != "ext4" && p.fs != "xfs" {
        return Err(ApiError::bad("quotas disponibles uniquement en ext4 et XFS"));
    }
    let dev = crate::storage::data_dev(&p).ok_or_else(|| ApiError::bad("volume sans périphérique"))?;
    let st2 = st.clone();
    let job = st.jobs.spawn("storage", &format!("Activation des quotas sur « {} »", p.name), move |_j, _jid| async move {
        cmd::run("umount", &[&p.mountpoint]).await.map_err(|e| anyhow::anyhow!("le volume est utilisé (apps, VM, partages ?) : {e}"))?;
        if p.fs == "ext4" {
            cmd::run("tune2fs", &["-O", "quota,project", &dev]).await?;
        }
        st2.db().execute("UPDATE pools SET quota=1 WHERE name=?1", [&p.name])?;
        crate::storage::apply_mounts(&st2).await?;
        Ok("Quotas activés".into())
    });
    Ok(Json(json!({ "job": job })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/quotas", get(get_quotas))
        .route("/quotas/user", put(set_user))
        .route("/quotas/share", put(set_share))
        .route("/quotas/enable", post(enable))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse() {
        let ext = "*** Report for user quotas on device /dev/md0\nBlock grace time: 7days; Inode grace time: 7days\n                        Block limits                File limits\nUser            used    soft    hard  grace    used  soft  hard  grace\n----------------------------------------------------------------------\nroot      --      20       0       0              2     0     0\nbob       +-  2048000       0 1024000  6days     12     0     0\n";
        let m = parse_report(ext, false);
        assert_eq!(m["bob"], (2048000 * 1024, 1024000 * 1024));
        let x = "bob 1024 0 2048 00 [--------]\n#10023 5 0 0 00 [--------]\n";
        let m = parse_report(x, true);
        assert_eq!(m["10023"].0, 5 * 1024);
        assert!(project_id("Films") >= 10000);
    }
}
