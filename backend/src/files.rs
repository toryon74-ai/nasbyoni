//! Gestionnaire de fichiers web : parcourir, envoyer, télécharger, renommer, copier…
//! Accès limité à /DATA, aux volumes (/mnt/pools) et aux disques cloud (/mnt/cloud).

use crate::{
    auth::AuthUser,
    cmd,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{
    body::Body,
    extract::{Multipart, Query, State},
    http::header,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use futures::TryStreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

fn roots(st: &AppState) -> Vec<PathBuf> {
    vec![
        PathBuf::from(&st.cfg.data_root),
        PathBuf::from(&st.cfg.pools_root),
        PathBuf::from(&st.cfg.cloud_root),
        PathBuf::from(&st.cfg.remote_root),
        PathBuf::from(&st.cfg.images_root),
    ]
}

/// Vérifie qu'un chemin reste dans les racines autorisées (anti "../").
pub fn check_path(st: &AppState, p: &str, must_exist: bool) -> ApiResult<PathBuf> {
    let p = PathBuf::from(p);
    if !p.is_absolute() {
        return Err(ApiError::bad("chemin absolu attendu"));
    }
    let canon = if must_exist {
        p.canonicalize().map_err(|_| ApiError::not_found("fichier introuvable"))?
    } else {
        let parent = p.parent().ok_or_else(|| ApiError::bad("chemin invalide"))?;
        let name = p.file_name().ok_or_else(|| ApiError::bad("chemin invalide"))?;
        let n = name.to_string_lossy();
        if n == ".." || n == "." || n.contains('/') {
            return Err(ApiError::bad("nom invalide"));
        }
        parent.canonicalize().map_err(|_| ApiError::not_found("dossier introuvable"))?.join(name)
    };
    let ok = roots(st).iter().any(|r| {
        let r = r.canonicalize().unwrap_or_else(|_| r.clone());
        canon.starts_with(&r)
    });
    if !ok {
        return Err(ApiError::forbidden("accès refusé en dehors des dossiers du NAS"));
    }
    if canon.components().any(|c| c.as_os_str() == ".nasbyoni" || c.as_os_str() == ".system" || c.as_os_str() == crate::trash::DIR) {
        return Err(ApiError::forbidden("dossier système protégé"));
    }
    Ok(canon)
}

/// Droits d'un compte non administrateur : uniquement les dossiers partagés auxquels il a droit
/// (mêmes règles que pour SMB). Les administrateurs voient tout (sauf l'état interne du NAS).
pub fn authorize(st: &AppState, u: &AuthUser, p: &FsPath, write: bool) -> ApiResult<()> {
    if write && u.role == "readonly" {
        return Err(ApiError::forbidden("compte en lecture seule"));
    }
    if u.is_admin() {
        return Ok(());
    }
    for s in crate::shares::load(st) {
        let root = PathBuf::from(&s.path);
        let root = root.canonicalize().unwrap_or(root);
        if !p.starts_with(&root) {
            continue;
        }
        let open_to_all = s.guest || (s.ro_users.is_empty() && s.rw_users.is_empty());
        let can_rw = open_to_all || s.rw_users.contains(&u.username);
        let can_ro = can_rw || s.ro_users.contains(&u.username);
        if (write && can_rw) || (!write && can_ro) {
            return Ok(());
        }
    }
    Err(ApiError::forbidden("vous n'avez pas accès à ce dossier"))
}

fn can_write(u: &AuthUser) -> ApiResult<()> {
    if u.role == "readonly" {
        Err(ApiError::forbidden("compte en lecture seule"))
    } else {
        Ok(())
    }
}

async fn get_roots(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    if !u.is_admin() {
        let v: Vec<Value> = crate::shares::load(&st)
            .into_iter()
            .filter(|s| authorize(&st, &u, &PathBuf::from(&s.path).canonicalize().unwrap_or_else(|_| PathBuf::from(&s.path)), false).is_ok())
            .map(|s| json!({ "name": s.name, "path": s.path, "kind": "share" }))
            .collect();
        return Ok(Json(v));
    }
    let mut v = vec![json!({ "name": "DATA", "path": st.cfg.data_root, "kind": "system" })];
    for p in crate::storage::load_pools(&st) {
        v.push(json!({ "name": p.name, "path": p.mountpoint, "kind": "pool" }));
    }
    for r in crate::remote::load(&st) {
        let path = PathBuf::from(&st.cfg.remote_root).join(&r.name);
        if crate::remote::is_mounted(&path) {
            v.push(json!({ "name": r.name, "path": path, "kind": "remote" }));
        }
    }
    for m in crate::images::mounted(&st) {
        v.push(json!({ "name": m.0, "path": m.1, "kind": "image" }));
    }
    if let Ok(rd) = std::fs::read_dir(&st.cfg.cloud_root) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                v.push(json!({ "name": e.file_name().to_string_lossy(), "path": e.path(), "kind": "cloud" }));
            }
        }
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct PathQ {
    path: String,
    #[serde(default)]
    hidden: bool,
}

async fn list(u: AuthUser, State(st): State<AppState>, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let dir = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &dir, false)?;
    let mut entries = vec![];
    let mut rd = tokio::fs::read_dir(&dir).await?;
    while let Some(e) = rd.next_entry().await? {
        let name = e.file_name().to_string_lossy().to_string();
        if name == crate::trash::DIR || name == ".nasbyoni" {
            continue;
        }
        if !q.hidden && name.starts_with('.') {
            continue;
        }
        let md = match e.metadata().await { Ok(m) => m, Err(_) => continue };
        let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        entries.push(json!({
            "name": name, "path": e.path(), "is_dir": md.is_dir(), "size": md.len(), "mtime": mtime,
            "ext": FsPath::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default(),
        }));
    }
    entries.sort_by(|a, b| {
        b["is_dir"].as_bool().cmp(&a["is_dir"].as_bool())
            .then(a["name"].as_str().unwrap_or("").to_lowercase().cmp(&b["name"].as_str().unwrap_or("").to_lowercase()))
    });
    Ok(Json(json!({ "path": dir, "entries": entries })))
}

#[derive(Deserialize)]
struct DlQ {
    path: String,
    /// affichage dans le navigateur (aperçu) au lieu d'un téléchargement
    #[serde(default)]
    inline: bool,
}

/// Types que le navigateur peut afficher sans risque. Tout ce qui peut exécuter du script
/// (HTML, SVG, XML…) est servi en texte brut : un fichier piégé ne peut pas voler la session.
fn mime_for(ext: &str) -> (&'static str, bool) {
    match ext {
        "jpg" | "jpeg" => ("image/jpeg", true),
        "png" => ("image/png", true),
        "gif" => ("image/gif", true),
        "webp" => ("image/webp", true),
        "avif" => ("image/avif", true),
        "bmp" => ("image/bmp", true),
        "ico" => ("image/x-icon", true),
        "pdf" => ("application/pdf", true),
        "mp4" | "m4v" => ("video/mp4", true),
        "webm" => ("video/webm", true),
        "mkv" => ("video/x-matroska", true),
        "mov" => ("video/quicktime", true),
        "ogv" => ("video/ogg", true),
        "mp3" => ("audio/mpeg", true),
        "m4a" | "aac" => ("audio/mp4", true),
        "flac" => ("audio/flac", true),
        "wav" => ("audio/wav", true),
        "ogg" | "oga" | "opus" => ("audio/ogg", true),
        "txt" | "md" | "log" | "ini" | "conf" | "cfg" | "csv" | "json" | "yml" | "yaml" | "toml" | "xml" | "html" | "htm"
        | "svg" | "sh" | "py" | "js" | "ts" | "rs" | "c" | "h" | "cpp" | "css" | "nfo" | "srt" | "env" | "properties" => ("text/plain; charset=utf-8", true),
        _ => ("application/octet-stream", false),
    }
}

fn parse_range(h: &str, len: u64) -> Option<(u64, u64)> {
    let r = h.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = r.split_once('-')?;
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (len.saturating_sub(n), len.checked_sub(1)?)
    } else {
        let s: u64 = a.parse().ok()?;
        let e: u64 = if b.is_empty() { len.checked_sub(1)? } else { b.parse::<u64>().ok()?.min(len.checked_sub(1)?) };
        (s, e)
    };
    (start <= end && end < len).then_some((start, end))
}

async fn download(u: AuthUser, State(st): State<AppState>, Query(q): Query<DlQ>, headers: axum::http::HeaderMap) -> ApiResult<Response> {
    let p = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &p, false)?;
    if p.is_dir() {
        return Err(ApiError::bad("impossible de télécharger un dossier directement"));
    }
    serve_file(&p, q.inline, &headers).await
}

/// Envoie un fichier (avec reprise/plages) — partagé avec les liens publics.
pub async fn serve_file(p: &FsPath, inline: bool, headers: &axum::http::HeaderMap) -> ApiResult<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let mut f = tokio::fs::File::open(&p).await?;
    let len = f.metadata().await?.len();
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "fichier".into());
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (mime, viewable) = mime_for(&ext);
    let inline = inline && viewable;
    let disp = if inline { "inline" } else { "attachment" };
    let mut rb = Response::builder()
        .header(header::CONTENT_TYPE, if inline { mime } else { "application/octet-stream" })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, format!("{disp}; filename*=UTF-8''{}", urlencode(&name)))
        .header("X-Content-Type-Options", "nosniff")
        .header(header::CACHE_CONTROL, "private, max-age=300");
    if inline && ext != "pdf" {
        // défense en profondeur : aucun script ne peut tourner dans un aperçu
        rb = rb.header("Content-Security-Policy", "sandbox; default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'");
    }
    if let Some((start, end)) = headers.get(header::RANGE).and_then(|h| h.to_str().ok()).and_then(|h| parse_range(h, len)) {
        f.seek(std::io::SeekFrom::Start(start)).await?;
        let n = end - start + 1;
        let body = Body::from_stream(ReaderStream::new(f.take(n)));
        return Ok(rb
            .status(axum::http::StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
            .header(header::CONTENT_LENGTH, n)
            .body(body)
            .unwrap());
    }
    Ok(rb.header(header::CONTENT_LENGTH, len).body(Body::from_stream(ReaderStream::new(f))).unwrap())
}

/// Miniature JPEG 320 px (images, vidéos, PDF), gardée en cache.
async fn thumb(u: AuthUser, State(st): State<AppState>, Query(q): Query<DlQ>) -> ApiResult<Response> {
    let p = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &p, false)?;
    let md = std::fs::metadata(&p)?;
    let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let key = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(p.to_string_lossy().as_bytes());
        h.update(mtime.to_le_bytes());
        format!("{:x}", h.finalize())
    };
    let dir = PathBuf::from(&st.cfg.state_dir).join("thumbs");
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join(format!("{key}.jpg"));
    if !out.exists() {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let src = p.to_string_lossy().to_string();
        let dst = out.to_string_lossy().to_string();
        let ok = if ext == "pdf" {
            let base = dst.trim_end_matches(".jpg").to_string();
            cmd::try_run("pdftoppm", &["-jpeg", "-f", "1", "-l", "1", "-scale-to", "320", "-singlefile", &src, &base]).await.0 == 0
        } else {
            let video = matches!(ext.as_str(), "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "ogv");
            let mut args: Vec<&str> = vec!["-hide_banner", "-loglevel", "error", "-y"];
            if video { args.extend(["-ss", "5"]); }
            args.extend(["-i", &src, "-frames:v", "1", "-vf", "thumbnail,scale=320:-2", "-q:v", "5", &dst]);
            let ok = cmd::try_run("ffmpeg", &args).await.0 == 0;
            if !ok && video {
                // vidéo plus courte que 5 s
                cmd::try_run("ffmpeg", &["-hide_banner", "-loglevel", "error", "-y", "-i", &src, "-frames:v", "1", "-vf", "scale=320:-2", &dst]).await.0 == 0
            } else { ok }
        };
        if !ok || !out.exists() {
            return Err(ApiError::not_found("pas de miniature"));
        }
    }
    let data = tokio::fs::read(&out).await?;
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .body(Body::from(data))
        .unwrap())
}

pub fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Envoi de fichiers en flux (pas de limite de taille, utile pour les ISO aussi)
pub async fn stream_upload(dir: &FsPath, mut mp: Multipart) -> ApiResult<Vec<String>> {
    let mut saved = vec![];
    while let Some(field) = mp.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        let Some(fname) = field.file_name().map(|s| s.to_string()) else { continue };
        let fname = FsPath::new(&fname).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if fname.is_empty() || fname.starts_with('.') {
            continue;
        }
        let dest = dir.join(&fname);
        let tmp = dir.join(format!(".{fname}.part"));
        let mut f = tokio::fs::File::create(&tmp).await?;
        let mut stream = field.map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e));
        while let Some(chunk) = stream.try_next().await? {
            f.write_all(&chunk).await?;
        }
        f.flush().await?;
        tokio::fs::rename(&tmp, &dest).await?;
        saved.push(fname);
    }
    Ok(saved)
}

async fn upload(u: AuthUser, State(st): State<AppState>, Query(q): Query<PathQ>, mp: Multipart) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let dir = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &dir, true)?;
    let saved = stream_upload(&dir, mp).await?;
    Ok(Json(json!({ "saved": saved })))
}

/// Envoi depuis l'appli Android (jeton d'appareil, droits de son propriétaire).
/// Le dossier de destination est créé au besoin (ex. /DATA/Photos/Téléphone de Jean/2026-12).
async fn device_upload(d: crate::notify::DeviceUser, State(st): State<AppState>, Query(q): Query<PathQ>, mp: Multipart) -> ApiResult<Json<Value>> {
    let u = d.user;
    can_write(&u)?;
    // le dossier le plus proche qui existe doit être autorisé ; le reste est créé (noms simples seulement)
    let want = PathBuf::from(&q.path);
    let mut base = want.clone();
    let mut rest: Vec<String> = vec![];
    while !base.exists() {
        let n = base.file_name().map(|n| n.to_string_lossy().to_string()).ok_or_else(|| ApiError::bad("chemin invalide"))?;
        if n == ".." || n == "." || n.starts_with('.') || n.len() > 120 {
            return Err(ApiError::bad("nom de dossier invalide"));
        }
        rest.insert(0, n);
        base = base.parent().ok_or_else(|| ApiError::bad("chemin invalide"))?.to_path_buf();
        if rest.len() > 4 {
            return Err(ApiError::bad("chemin trop profond"));
        }
    }
    let mut dir = check_path(&st, &base.to_string_lossy(), true)?;
    authorize(&st, &u, &dir, true)?;
    for n in rest {
        dir = dir.join(n);
        if !dir.exists() {
            tokio::fs::create_dir(&dir).await?;
        }
    }
    let saved = stream_upload(&dir, mp).await?;
    Ok(Json(json!({ "saved": saved })))
}

async fn device_roots(d: crate::notify::DeviceUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    get_roots(d.user, State(st)).await
}

#[derive(Deserialize)]
struct PathBody {
    path: String,
}

async fn mkdir(u: AuthUser, State(st): State<AppState>, Json(b): Json<PathBody>) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let p = check_path(&st, &b.path, false)?;
    authorize(&st, &u, &p, true)?;
    tokio::fs::create_dir(&p).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Rename {
    path: String,
    new_name: String,
}

async fn rename(u: AuthUser, State(st): State<AppState>, Json(r): Json<Rename>) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let src = check_path(&st, &r.path, true)?;
    authorize(&st, &u, &src, true)?;
    let dst = src.parent().unwrap().join(&r.new_name);
    let dst = check_path(&st, &dst.to_string_lossy(), false)?;
    authorize(&st, &u, &dst, true)?;
    if dst.exists() {
        return Err(ApiError::bad("un élément porte déjà ce nom"));
    }
    tokio::fs::rename(&src, &dst).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Paths {
    paths: Vec<String>,
}

async fn delete(u: AuthUser, State(st): State<AppState>, Json(p): Json<Paths>) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let mut trashed = 0;
    for path in &p.paths {
        let pb = check_path(&st, path, true)?;
        authorize(&st, &u, &pb, true)?;
        if roots(&st).iter().any(|r| r == &pb) || pb.parent().map(|x| x == FsPath::new(&st.cfg.pools_root)).unwrap_or(false) {
            return Err(ApiError::bad("impossible de supprimer un dossier racine"));
        }
        if crate::trash::move_to_trash(&st, &u.username, &pb).await? {
            trashed += 1;
            continue;
        }
        if pb.is_dir() {
            tokio::fs::remove_dir_all(&pb).await?;
        } else {
            tokio::fs::remove_file(&pb).await?;
        }
    }
    Ok(Json(json!({ "ok": true, "trashed": trashed })))
}

#[derive(Deserialize)]
struct CopyReq {
    paths: Vec<String>,
    dest: String,
    #[serde(rename = "move", default)]
    mv: bool,
}

async fn copy(u: AuthUser, State(st): State<AppState>, Json(c): Json<CopyReq>) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let dest = check_path(&st, &c.dest, true)?;
    authorize(&st, &u, &dest, true)?;
    let mut srcs = vec![];
    for p in &c.paths {
        srcs.push(check_path(&st, p, true)?);
        authorize(&st, &u, srcs.last().unwrap(), c.mv)?;
    }
    let title = format!("{} de {} élément(s)", if c.mv { "Déplacement" } else { "Copie" }, srcs.len());
    let mv = c.mv;
    let id = st.jobs.spawn("files", &title, move |jobs, jid| async move {
        for (i, s) in srcs.iter().enumerate() {
            jobs.progress(&jid, 100.0 * i as f32 / srcs.len() as f32, &s.to_string_lossy());
            let s = s.to_string_lossy().to_string();
            let d = dest.to_string_lossy().to_string();
            if mv {
                cmd::run("mv", &["-n", &s, &d]).await?;
            } else {
                cmd::run("cp", &["-a", "-n", &s, &d]).await?;
            }
        }
        Ok("Terminé".into())
    });
    Ok(Json(json!({ "job": id })))
}

async fn read_text(u: AuthUser, State(st): State<AppState>, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let p = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &p, false)?;
    let md = tokio::fs::metadata(&p).await?;
    if md.len() > 2 * 1024 * 1024 {
        return Err(ApiError::bad("fichier trop gros pour l'éditeur (2 Mo max)"));
    }
    let bytes = tokio::fs::read(&p).await?;
    let text = String::from_utf8(bytes).map_err(|_| ApiError::bad("ce n'est pas un fichier texte"))?;
    Ok(Json(json!({ "content": text })))
}

#[derive(Deserialize)]
struct WriteReq {
    path: String,
    content: String,
}

async fn write_text(u: AuthUser, State(st): State<AppState>, Json(w): Json<WriteReq>) -> ApiResult<Json<Value>> {
    can_write(&u)?;
    let p = check_path(&st, &w.path, false)?;
    authorize(&st, &u, &p, true)?;
    tokio::fs::write(&p, w.content).await?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/files/roots", get(get_roots))
        .route("/files/list", get(list))
        .route("/files/download", get(download))
        .route("/files/thumb", get(thumb))
        .route("/device/upload", post(device_upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/device/roots", get(device_roots))
        .route("/files/upload", post(upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/files/mkdir", post(mkdir))
        .route("/files/rename", post(rename))
        .route("/files/delete", post(delete))
        .route("/files/copy", post(copy))
        .route("/files/read", get(read_text))
        .route("/files/usage", get(usage))
        .route("/files/search", get(search))
        .route("/files/write", post(write_text))
}

/// Analyseur d'espace : taille de chaque élément d'un dossier (sans changer de disque).
async fn usage(u: AuthUser, State(st): State<AppState>, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let dir = check_path(&st, &q.path, true)?;
    authorize(&st, &u, &dir, false)?;
    if !dir.is_dir() {
        return Err(ApiError::bad("ce n'est pas un dossier"));
    }
    let d = dir.to_string_lossy().to_string();
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(180),
        tokio::process::Command::new("du").args(["-x", "-B1", "-d1", "--", &d]).output(),
    )
    .await
    .map_err(|_| ApiError::bad("analyse trop longue (dossier énorme) : descendez dans un sous-dossier"))??;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut total = 0u64;
    let mut items = vec![];
    let mut files_size = 0u64;
    for line in text.lines() {
        let Some((sz, path)) = line.split_once('\t') else { continue };
        let sz: u64 = sz.trim().parse().unwrap_or(0);
        let pb = PathBuf::from(path);
        if pb == dir {
            total = sz;
            continue;
        }
        let name = pb.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name == crate::trash::DIR || name == ".nasbyoni" {
            items.push(json!({ "name": if name == ".nasbyoni" { "(système)".to_string() } else { "(corbeille)".to_string() }, "path": null, "size": sz, "dir": true, "special": true }));
            continue;
        }
        items.push(json!({ "name": name, "path": path, "size": sz, "dir": true }));
    }
    // fichiers directement dans le dossier (du -d1 ne les liste pas)
    let mut big_files = vec![];
    if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            if let Ok(m) = e.metadata().await {
                if m.is_file() {
                    use std::os::unix::fs::MetadataExt;
                    let sz = m.blocks() * 512;
                    files_size += sz;
                    big_files.push((sz, e.file_name().to_string_lossy().to_string(), e.path().to_string_lossy().to_string()));
                }
            }
        }
    }
    big_files.sort_by(|a, b| b.0.cmp(&a.0));
    for (sz, name, path) in big_files.iter().take(30) {
        items.push(json!({ "name": name, "path": path, "size": sz, "dir": false }));
    }
    let shown: u64 = big_files.iter().take(30).map(|f| f.0).sum();
    if files_size > shown {
        items.push(json!({ "name": format!("{} autres fichiers", big_files.len() - 30), "path": null, "size": files_size - shown, "dir": false, "special": true }));
    }
    items.sort_by(|a, b| b["size"].as_u64().cmp(&a["size"].as_u64()));
    let fs = cmd::run("df", &["-B1", "--output=size,avail", &d]).await.unwrap_or_default();
    let nums: Vec<u64> = fs.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    Ok(Json(json!({
        "path": d, "total": total, "items": items,
        "disk": { "size": nums.first(), "avail": nums.get(1) },
        "parent": if roots(&st).iter().any(|r| r.canonicalize().map(|r| r == dir).unwrap_or(false)) { None } else { dir.parent().map(|p| p.to_string_lossy().to_string()) },
    })))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    /// dossier où chercher (par défaut : tous les emplacements accessibles)
    path: Option<String>,
}

/// Recherche de fichiers et dossiers par nom (sans tenir compte des majuscules ni des accents simples).
async fn search(u: AuthUser, State(st): State<AppState>, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    let term = q.q.trim().to_string();
    if term.chars().count() < 2 {
        return Err(ApiError::bad("tapez au moins 2 caractères"));
    }
    let bases: Vec<PathBuf> = match q.path.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => vec![check_path(&st, p, true)?],
        None => {
            // emplacements visibles par ce compte (comme le panneau de gauche de Fichiers)
            let Json(v) = get_roots(u.clone(), State(st.clone())).await?;
            v.iter().filter_map(|r| r["path"].as_str()).filter_map(|p| PathBuf::from(p).canonicalize().ok()).collect()
        }
    };
    let mut bases: Vec<PathBuf> = bases.into_iter().filter(|b| authorize(&st, &u, b, false).is_ok()).collect();
    // un emplacement déjà inclus dans un autre n'est pas parcouru deux fois
    bases.sort();
    bases.dedup();
    let all = bases.clone();
    bases.retain(|b| !all.iter().any(|o| o != b && b.starts_with(o)));
    // caractères spéciaux de find neutralisés
    let pat: String = term.chars().map(|c| if "*?[]\\".contains(c) { '?' } else { c }).collect();
    let mut out = vec![];
    let mut truncated = false;
    for b in bases {
        let bs = b.to_string_lossy().to_string();
        let r = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            tokio::process::Command::new("find")
                .args([&bs, "-xdev", "(", "-name", ".nasbyoni", "-o", "-name", crate::trash::DIR, "-o", "-name", ".system", ")", "-prune", "-o",
                    "-iname", &format!("*{pat}*"), "-printf", "%y\t%s\t%T@\t%p\n"])
                .output(),
        )
        .await;
        let Ok(Ok(o)) = r else { truncated = true; continue };
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let mut it = line.splitn(4, '\t');
            let (Some(kind), Some(size), Some(mt), Some(path)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
            let p = PathBuf::from(path);
            // droits vérifiés élément par élément (dossiers privés d'autres comptes)
            if authorize(&st, &u, &p, false).is_err() {
                continue;
            }
            out.push(json!({
                "path": path, "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "dir": kind == "d", "size": size.parse::<u64>().unwrap_or(0), "mtime": mt.split('.').next().and_then(|x| x.parse::<i64>().ok()),
            }));
            if out.len() >= 300 {
                truncated = true;
                break;
            }
        }
        if out.len() >= 300 {
            break;
        }
    }
    Ok(Json(json!({ "items": out, "truncated": truncated })))
}
