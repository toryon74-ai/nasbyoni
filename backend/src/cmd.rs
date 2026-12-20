//! Petits utilitaires pour lancer les commandes système (mdadm, virsh, docker…).

use anyhow::{anyhow, Result};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Lance une commande et renvoie stdout. Échoue si le code de sortie n'est pas 0.
pub async fn run(prog: &str, args: &[&str]) -> Result<String> {
    tracing::debug!("exec: {prog} {}", args.join(" "));
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| anyhow!("impossible de lancer {prog} : {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let so = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(anyhow!(
            "{prog} {} a échoué : {}",
            args.first().copied().unwrap_or(""),
            if err.is_empty() { so } else { err }
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Variante avec des arguments possédés (pratique quand on construit la liste).
pub async fn run_owned(prog: &str, args: &[String]) -> Result<String> {
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    run(prog, &refs).await
}

/// Lance une commande sans échouer : renvoie (code, stdout, stderr).
pub async fn try_run(prog: &str, args: &[&str]) -> (i32, String, String) {
    match Command::new(prog).args(args).stdin(Stdio::null()).output().await {
        Ok(o) => (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).to_string(),
            String::from_utf8_lossy(&o.stderr).to_string(),
        ),
        Err(e) => (-1, String::new(), e.to_string()),
    }
}

/// Lance une commande en lui passant `input` sur stdin.
pub async fn run_stdin(prog: &str, args: &[&str], input: &str) -> Result<String> {
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow!("impossible de lancer {prog} : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).await?;
    }
    let out = child.wait_with_output().await?;
    if !out.status.success() {
        return Err(anyhow!(
            "{prog} a échoué : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Lance un script shell (bash -c).
pub async fn sh(script: &str) -> Result<String> {
    run("bash", &["-c", script]).await
}

/// Le programme existe-t-il dans le PATH ?
pub fn which(prog: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|p| p.join(prog).is_file()))
        .unwrap_or(false)
}

/// Échappe une valeur pour l'insérer dans un script shell entre quotes simples.
pub fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Nom "sûr" : lettres, chiffres, tiret, underscore, point. Sert pour les noms de VM, pools, apps…
pub fn safe_name(s: &str) -> Result<String> {
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        && !s.starts_with('.')
        && !s.starts_with('-');
    if ok {
        Ok(s.to_string())
    } else {
        Err(anyhow!(
            "nom invalide « {s} » (lettres, chiffres, - _ . uniquement, 64 caractères max)"
        ))
    }
}

/// Vérifie qu'un chemin de périphérique ressemble à /dev/xxx
pub fn safe_dev(s: &str) -> Result<String> {
    let ok = s.starts_with("/dev/")
        && s[5..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '-' || c == '_' || c == ':');
    if ok {
        Ok(s.to_string())
    } else {
        Err(anyhow!("périphérique invalide « {s} »"))
    }
}
