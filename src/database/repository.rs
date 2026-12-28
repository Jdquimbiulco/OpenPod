use crate::core::models::{DeviceInfo, Track};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn upsert_device(c: &Connection, d: &DeviceInfo) -> Result<()> {
    c.execute(
        "INSERT INTO devices(udid,name,model,ios,last_seen) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(udid) DO UPDATE SET name=?2, model=?3, ios=?4, last_seen=?5",
        params![d.udid, d.name, d.product_type, d.ios_version, now()],
    )?;
    Ok(())
}

pub fn get_meta(c: &Connection, udid: &str, rel: &str, size: u64, mtime: i64) -> Option<Track> {
    c.query_row(
        "SELECT title,artist,album,genre,duration_ms,format,year FROM file_meta
         WHERE udid=?1 AND rel_path=?2 AND size=?3 AND mtime=?4",
        params![udid, rel, size as i64, mtime],
        |r| {
            Ok(Track {
                rel_path: rel.to_string(),
                title: r.get(0)?,
                artist: r.get(1)?,
                album: r.get(2)?,
                genre: r.get(3)?,
                duration_ms: r.get::<_, i64>(4)? as u64,
                format: r.get(5)?,
                year: r.get::<_, i64>(6)? as u32,
                size,
                duplicate: false,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

pub fn put_meta(c: &Connection, udid: &str, t: &Track, mtime: i64) -> Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO file_meta(udid,rel_path,size,mtime,title,artist,album,genre,duration_ms,format,year)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            udid, t.rel_path, t.size as i64, mtime, t.title, t.artist, t.album, t.genre,
            t.duration_ms as i64, t.format, t.year as i64
        ],
    )?;
    Ok(())
}

pub fn log_op(c: &Connection, udid: &str, kind: &str, detail: &str, status: &str) {
    let _ = c.execute(
        "INSERT INTO operations(ts,udid,kind,detail,status) VALUES(?1,?2,?3,?4,?5)",
        params![now(), udid, kind, detail, status],
    );
}

pub fn save_sync_state(c: &Connection, udid: &str, count: usize, source: &str) {
    let _ = c.execute(
        "INSERT INTO sync_state(udid,last_scan,track_count,source) VALUES(?1,?2,?3,?4)
         ON CONFLICT(udid) DO UPDATE SET last_scan=?2, track_count=?3, source=?4",
        params![udid, now(), count as i64, source],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_roundtrip_and_invalidation() {
        let c = Connection::open_in_memory().unwrap();
        crate::database::init(&c).unwrap();
        let t = Track {
            rel_path: "iTunes_Control/Music/F00/A.mp3".into(),
            title: "T".into(),
            size: 10,
            ..Default::default()
        };
        put_meta(&c, "U", &t, 5).unwrap();
        assert!(get_meta(&c, "U", &t.rel_path, 10, 5).is_some());
        assert!(get_meta(&c, "U", &t.rel_path, 11, 5).is_none());
        assert!(get_meta(&c, "U", &t.rel_path, 10, 6).is_none());
    }
}
