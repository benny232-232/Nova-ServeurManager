//! Base SQLite (compatible avec le schéma SQLAlchemy de la version Python).
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use rusqlite::Connection;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Db {
    pub path: PathBuf,
}

impl Db {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn connect(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open(&self.path)?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Ok(conn)
    }
}

#[allow(dead_code)]
pub fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

/// Format SQLAlchemy/SQLite : `YYYY-MM-DD HH:MM:SS.ffffff` (UTC naïf).
pub fn to_db(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
}

pub fn now_db() -> String {
    to_db(Utc::now())
}

/// Format ISO 8601 UTC avec `+00:00`, comme les réponses Python (`isoformat()`).
pub fn iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Micros, false)
}

pub fn now_iso() -> String {
    iso(Utc::now())
}

#[allow(dead_code)]
pub fn db_cutoff(minutes: i64) -> String {
    to_db(Utc::now() - chrono::Duration::minutes(minutes))
}

#[allow(dead_code)]
pub fn db_seconds_ago(seconds: i64) -> String {
    to_db(Utc::now() - chrono::Duration::seconds(seconds))
}

pub fn parse_db(value: &str) -> Option<DateTime<Utc>> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    for fmt in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, fmt) {
            return Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc));
        }
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(text) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc));
    }
    None
}

/// Convertit une date stockée en base au format ISO (`...T...+00:00`).
pub fn iso_from_db(value: Option<String>) -> Option<String> {
    value.and_then(|v| parse_db(&v)).map(iso)
}

pub fn iso_owned_from_db(value: &str) -> String {
    parse_db(value).map(iso).unwrap_or_else(|| value.to_string())
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    username VARCHAR(64) NOT NULL,
    password_hash TEXT NOT NULL,
    role VARCHAR(16) NOT NULL,
    is_active BOOLEAN NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    last_login_at DATETIME
);
CREATE UNIQUE INDEX IF NOT EXISTS ix_users_username ON users (username);

CREATE TABLE IF NOT EXISTS user_sessions (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id INTEGER NOT NULL,
    token_hash VARCHAR(64) NOT NULL,
    csrf_token VARCHAR(64) NOT NULL,
    ip_address VARCHAR(64),
    user_agent VARCHAR(255),
    created_at DATETIME NOT NULL,
    last_seen_at DATETIME NOT NULL,
    expires_at DATETIME NOT NULL,
    revoked_at DATETIME,
    FOREIGN KEY(user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_user_sessions_user_id ON user_sessions (user_id);
CREATE UNIQUE INDEX IF NOT EXISTS ix_user_sessions_token_hash ON user_sessions (token_hash);

CREATE TABLE IF NOT EXISTS audit_logs (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    created_at DATETIME NOT NULL,
    user_id INTEGER,
    username VARCHAR(64),
    action VARCHAR(64) NOT NULL,
    target VARCHAR(255),
    detail TEXT,
    ip_address VARCHAR(64),
    success BOOLEAN NOT NULL
);
CREATE INDEX IF NOT EXISTS ix_audit_logs_created_at ON audit_logs (created_at);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id INTEGER NOT NULL PRIMARY KEY,
    data TEXT NOT NULL,
    updated_at DATETIME NOT NULL,
    FOREIGN KEY(user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS notifications (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    created_at DATETIME NOT NULL,
    kind VARCHAR(64) NOT NULL,
    severity VARCHAR(16) NOT NULL,
    title VARCHAR(200) NOT NULL,
    message TEXT NOT NULL,
    data TEXT,
    read_at DATETIME
);
CREATE INDEX IF NOT EXISTS ix_notifications_created_at ON notifications (created_at);

CREATE TABLE IF NOT EXISTS metric_samples (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    ts DATETIME NOT NULL,
    cpu FLOAT NOT NULL,
    ram_percent FLOAT NOT NULL,
    ram_used FLOAT NOT NULL,
    ram_total FLOAT NOT NULL,
    swap_percent FLOAT NOT NULL,
    disk_percent FLOAT NOT NULL,
    disk_used FLOAT NOT NULL,
    disk_total FLOAT NOT NULL,
    net_in FLOAT NOT NULL,
    net_out FLOAT NOT NULL,
    temperature FLOAT,
    load1 FLOAT NOT NULL
);
CREATE INDEX IF NOT EXISTS ix_metric_samples_ts ON metric_samples (ts);

CREATE TABLE IF NOT EXISTS backups (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    name VARCHAR(120) NOT NULL,
    kind VARCHAR(40) NOT NULL,
    filename VARCHAR(255) NOT NULL,
    size_bytes INTEGER NOT NULL,
    sha256 VARCHAR(64) NOT NULL,
    created_at DATETIME NOT NULL,
    created_by VARCHAR(64),
    notes TEXT NOT NULL DEFAULT '',
    meta TEXT
);
CREATE INDEX IF NOT EXISTS ix_backups_created_at ON backups (created_at);
"#;

pub fn init_db(db: &Db) -> rusqlite::Result<()> {
    if let Some(parent) = db.path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = db.connect()?;
    let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0)).unwrap_or_default();
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

/// Recherche un utilisateur par nom et renvoie ses infos publiques (helper commun).
#[allow(dead_code)]
pub fn json_to_db_text(detail: Option<&serde_json::Value>) -> Option<String> {
    match detail {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}
