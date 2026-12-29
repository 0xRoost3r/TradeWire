use crate::state::{Keyframe, StrategyContract};
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::Path;

pub fn init_db(db_path: &Path) -> Result<()> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;

        CREATE TABLE IF NOT EXISTS strategies (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            rev INTEGER NOT NULL,
            login TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            model_used TEXT NOT NULL,
            latency_ms INTEGER NOT NULL,
            trigger_kind TEXT NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_strategies_login_rev ON strategies(login, rev DESC);

        CREATE TABLE IF NOT EXISTS keyframes (
            id TEXT PRIMARY KEY,
            login TEXT NOT NULL,
            trigger_type TEXT NOT NULL,
            price REAL,
            time_utc TEXT,
            action TEXT NOT NULL,
            note TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS hits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            keyframe_id TEXT NOT NULL,
            hit_price REAL,
            hit_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            level TEXT NOT NULL,
            source TEXT NOT NULL,
            message TEXT NOT NULL,
            payload_json TEXT,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS app_settings (
            key TEXT PRIMARY KEY,
            value_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        ",
    )?;
    Ok(())
}

pub fn save_strategy(
    db_path: &Path,
    strategy: &StrategyContract,
    trigger_kind: &str,
) -> Result<()> {
    let conn = Connection::open(db_path)?;
    let payload = serde_json::to_string(strategy)?;
    conn.execute(
        "INSERT INTO strategies (rev, login, payload_json, model_used, latency_ms, trigger_kind, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            strategy.rev as i64,
            strategy.login,
            payload,
            strategy.model_used,
            strategy.latency_ms as i64,
            trigger_kind,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn load_latest_strategy(db_path: &Path, login: &str) -> Result<Option<StrategyContract>> {
    if !db_path.is_file() {
        return Ok(None);
    }
    let conn = Connection::open(db_path)?;
    let payload: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM strategies WHERE login = ?1 ORDER BY rev DESC, id DESC LIMIT 1",
            params![login],
            |row| row.get(0),
        )
        .optional()?;

    match payload {
        Some(json_str) => {
            let parsed = serde_json::from_str::<StrategyContract>(&json_str)?;
            Ok(Some(parsed))
        }
        None => Ok(None),
    }
}

pub fn load_max_rev(db_path: &Path, login: &str) -> Result<u64> {
    if !db_path.is_file() {
        return Ok(0);
    }
    let conn = Connection::open(db_path)?;
    let rev: i64 = conn.query_row(
        "SELECT COALESCE(MAX(rev), 0) FROM strategies WHERE login = ?1",
        params![login],
        |row| row.get(0),
    )?;
    Ok(rev.max(0) as u64)
}

pub fn upsert_keyframe(db_path: &Path, login: &str, kf: &Keyframe) -> Result<()> {
    let conn = Connection::open(db_path)?;
    conn.execute(
        "INSERT INTO keyframes (id, login, trigger_type, price, time_utc, action, note, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET
           login = excluded.login,
           trigger_type = excluded.trigger_type,
           price = excluded.price,
           time_utc = excluded.time_utc,
           action = excluded.action,
           note = excluded.note,
           status = excluded.status",
        params![
            kf.id,
            login,
            kf.trigger_type,
            kf.price,
            kf.time_utc,
            kf.action,
            kf.note,
            kf.status,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub fn log_hit(db_path: &Path, keyframe_id: &str, hit_price: Option<f64>) -> Result<()> {
    let conn = Connection::open(db_path)?;
    conn.execute(
        "INSERT INTO hits (keyframe_id, hit_price, hit_at) VALUES (?1, ?2, ?3)",
        params![keyframe_id, hit_price, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub fn log_event(
    db_path: &Path,
    level: &str,
    source: &str,
    message: &str,
    payload_json: Option<&str>,
) -> Result<()> {
    let conn = Connection::open(db_path)?;
    conn.execute(
        "INSERT INTO events (level, source, message, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![level, source, message, payload_json, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub fn save_settings(db_path: &Path, settings: &crate::config::AppSettings) -> Result<()> {
    let conn = Connection::open(db_path)?;
    let value_json = serde_json::to_string(settings)?;
    conn.execute(
        "INSERT INTO app_settings (key, value_json, updated_at)
         VALUES ('default', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET
           value_json = excluded.value_json,
           updated_at = excluded.updated_at",
        params![value_json, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub fn load_settings(db_path: &Path) -> Result<Option<crate::config::AppSettings>> {
    if !db_path.is_file() {
        return Ok(None);
    }
    let conn = Connection::open(db_path)?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM app_settings WHERE key = 'default'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    match raw {
        Some(json_str) => {
            let mut parsed = serde_json::from_str::<crate::config::AppSettings>(&json_str)?;
            parsed.sanitize();
            Ok(Some(parsed))
        }
        None => Ok(None),
    }
}
