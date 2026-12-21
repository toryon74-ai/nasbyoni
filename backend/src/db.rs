use rusqlite::{params, Connection, OptionalExtension};

pub fn open(path: &std::path::Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        r#"
        PRAGMA journal_mode=WAL;
        PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            role TEXT NOT NULL DEFAULT 'user',
            totp_secret TEXT,
            totp_enabled INTEGER NOT NULL DEFAULT 0,
            lang TEXT NOT NULL DEFAULT 'fr',
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sessions (
            token TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            expires_at INTEGER NOT NULL,
            pending_2fa INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS devices (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at INTEGER NOT NULL,
            last_seen INTEGER
        );
        CREATE TABLE IF NOT EXISTS notifications (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at INTEGER NOT NULL,
            level TEXT NOT NULL,
            kind TEXT NOT NULL,
            title TEXT NOT NULL,
            body TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS cluster_peers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            token_out TEXT NOT NULL,
            token_in_hash TEXT NOT NULL UNIQUE,
            grp TEXT NOT NULL DEFAULT '',
            added_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS shares_public (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            owner_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            password_hash TEXT,
            expires_at INTEGER,
            max_downloads INTEGER,
            downloads INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS pools (
            name TEXT PRIMARY KEY,
            kind TEXT NOT NULL,          -- raid | merge | single
            level TEXT,                  -- 0,1,5,6,10 pour raid
            fs TEXT NOT NULL DEFAULT 'ext4',
            devices TEXT NOT NULL,       -- JSON
            md_dev TEXT,
            mountpoint TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS shares (
            name TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            smb INTEGER NOT NULL DEFAULT 1,
            nfs INTEGER NOT NULL DEFAULT 0,
            webdav INTEGER NOT NULL DEFAULT 0,
            ftp INTEGER NOT NULL DEFAULT 0,
            guest INTEGER NOT NULL DEFAULT 0,
            ro_users TEXT NOT NULL DEFAULT '[]',
            rw_users TEXT NOT NULL DEFAULT '[]',
            nfs_clients TEXT NOT NULL DEFAULT '*'
        );
        CREATE TABLE IF NOT EXISTS cloud (
            name TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            automount INTEGER NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS vms (
            name TEXT PRIMARY KEY,
            config TEXT NOT NULL,
            raw_xml INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS backups (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            source TEXT NOT NULL,
            dest TEXT NOT NULL,
            mode TEXT NOT NULL DEFAULT 'rsync',   -- rsync | rclone
            schedule TEXT NOT NULL,               -- JSON {kind, hour, minute, weekday}
            delete_extra INTEGER NOT NULL DEFAULT 0,
            enabled INTEGER NOT NULL DEFAULT 1,
            last_run INTEGER,
            last_status TEXT
        );
        CREATE TABLE IF NOT EXISTS appsources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT 'zip'      -- zip | dir
        );
        CREATE TABLE IF NOT EXISTS apps (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            icon TEXT,
            port TEXT,
            scheme TEXT,
            index_path TEXT,
            source TEXT,
            installed_at INTEGER NOT NULL
        );
        "#,
    )?;

    // migrations
    let _ = conn.execute("ALTER TABLE apps ADD COLUMN access TEXT NOT NULL DEFAULT 'users'", []);
    for m in [
        "ALTER TABLE pools ADD COLUMN lvm INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE pools ADD COLUMN cache TEXT",
        "ALTER TABLE pools ADD COLUMN quota INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE shares ADD COLUMN quota_bytes INTEGER NOT NULL DEFAULT 0",
    ] {
        let _ = conn.execute(m, []);
    }

    // Sources de la boutique par défaut : catalogue intégré + CasaOS/ZimaOS officiel
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM appsources", [], |r| r.get(0))?;
    if n == 0 {
        conn.execute(
            "INSERT INTO appsources(name,url,kind) VALUES (?1,?2,'dir')",
            params!["nasbyoni", "builtin"],
        )?;
        conn.execute(
            "INSERT INTO appsources(name,url,kind) VALUES (?1,?2,'zip')",
            params![
                "CasaOS / ZimaOS",
                "https://github.com/IceWhaleTech/CasaOS-AppStore/archive/refs/heads/main.zip"
            ],
        )?;
    }
    Ok(conn)
}

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
