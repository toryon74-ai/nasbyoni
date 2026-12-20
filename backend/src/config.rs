use std::path::PathBuf;

/// Chemins et réglages globaux. Tout est surchargeable par variable d'environnement
/// (pratique pour développer sur un PC classique).
#[derive(Clone, Debug)]
pub struct Config {
    pub listen: String,
    /// Passerelle des applications (origine séparée = isolation de sécurité)
    pub gateway_listen: String,
    /// Partition de données du système (comme ZimaOS : /DATA)
    pub data_root: String,
    /// État interne (base SQLite, rclone.conf…)
    pub state_dir: String,
    pub apps_dir: String,
    pub appdata_dir: String,
    pub iso_dir: String,
    pub vm_dir: String,
    pub pools_root: String,
    pub cloud_root: String,
    pub remote_root: String,
    pub images_root: String,
    pub www_dir: String,
    pub builtin_store: String,
    pub update_url: String,
    pub dev_mode: bool,
}

fn env(k: &str, d: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| d.to_string())
}

impl Config {
    pub fn from_env() -> Self {
        let data_root = env("NASBYONI_DATA", "/DATA");
        Config {
            listen: env("NASBYONI_LISTEN", "0.0.0.0:80"),
            gateway_listen: env("NASBYONI_GATEWAY", "0.0.0.0:8090"),
            state_dir: env("NASBYONI_STATE", &format!("{data_root}/.nasbyoni")),
            apps_dir: format!("{data_root}/.nasbyoni/apps"),
            appdata_dir: format!("{data_root}/AppData"),
            iso_dir: format!("{data_root}/ISOs"),
            vm_dir: format!("{data_root}/VMs"),
            pools_root: env("NASBYONI_POOLS", "/mnt/pools"),
            cloud_root: env("NASBYONI_CLOUD", "/mnt/cloud"),
            remote_root: env("NASBYONI_REMOTE", "/mnt/remote"),
            images_root: env("NASBYONI_IMAGES", "/mnt/images"),
            www_dir: env("NASBYONI_WWW", "/usr/lib/nasbyoni/www"),
            builtin_store: env("NASBYONI_STORE", "/usr/share/nasbyoni/appstore"),
            update_url: env(
                "NASBYONI_UPDATE_URL",
                "https://updates.nasbyoni.local/stable/latest.json",
            ),
            dev_mode: std::env::var("NASBYONI_DEV").is_ok(),
            data_root,
        }
    }

    pub fn ensure_dirs(&self) -> anyhow::Result<()> {
        for d in [
            &self.state_dir,
            &self.apps_dir,
            &self.appdata_dir,
            &self.iso_dir,
            &self.vm_dir,
            &format!("{}/Media", self.data_root),
            &format!("{}/Documents", self.data_root),
            &format!("{}/Downloads", self.data_root),
            &format!("{}/Backups", self.data_root),
        ] {
            std::fs::create_dir_all(d)?;
        }
        let _ = std::fs::create_dir_all(&self.pools_root);
        let _ = std::fs::create_dir_all(&self.cloud_root);
        let _ = std::fs::create_dir_all(&self.remote_root);
        let _ = std::fs::create_dir_all(&self.images_root);
        Ok(())
    }

    pub fn db_path(&self) -> PathBuf {
        PathBuf::from(format!("{}/nasbyoni.db", self.state_dir))
    }

    pub fn rclone_conf(&self) -> String {
        format!("{}/rclone.conf", self.state_dir)
    }
}
