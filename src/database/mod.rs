pub mod repository;

use anyhow::Result;
use rusqlite::Connection;
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    let d = dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("openpod");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Abre (y migra) la base de datos LOCAL de caché. Nunca toca la base del iPod.
pub fn open_cache() -> Result<Connection> {
    let conn = Connection::open(data_dir().join("cache.db"))?;
    init(&conn)?;
    Ok(conn)
}

pub fn init(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS devices(
            udid TEXT PRIMARY KEY, name TEXT, model TEXT, ios TEXT, last_seen INTEGER);
         CREATE TABLE IF NOT EXISTS file_meta(
            udid TEXT NOT NULL, rel_path TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
            title TEXT, artist TEXT, album TEXT, genre TEXT, duration_ms INTEGER, format TEXT, year INTEGER,
            PRIMARY KEY(udid, rel_path));
         CREATE TABLE IF NOT EXISTS operations(
            id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, udid TEXT, kind TEXT NOT NULL,
            detail TEXT, status TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS sync_state(
            udid TEXT PRIMARY KEY, last_scan INTEGER, track_count INTEGER, source TEXT);",
    )?;
    Ok(())
}
