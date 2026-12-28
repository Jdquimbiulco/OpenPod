use anyhow::{anyhow, Result};
use lofty::prelude::*;
use lofty::probe::Probe;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: u32,
    pub duration_ms: u64,
}

pub fn read_tags(path: &Path) -> Result<Tags> {
    let tagged = Probe::open(path)?.guess_file_type()?.read().map_err(|e| anyhow!("{e}"))?;
    let mut t = Tags {
        duration_ms: tagged.properties().duration().as_millis() as u64,
        ..Default::default()
    };
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        t.title = tag.title().map(|s| s.to_string()).unwrap_or_default();
        t.artist = tag.artist().map(|s| s.to_string()).unwrap_or_default();
        t.album = tag.album().map(|s| s.to_string()).unwrap_or_default();
        t.genre = tag.genre().map(|s| s.to_string()).unwrap_or_default();
        t.year = tag.year().unwrap_or(0);
    }
    Ok(t)
}

/// Carátula incrustada (bytes JPEG/PNG) si existe.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.pictures().first().map(|p| p.data().to_vec())
}

pub fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default()
}

pub fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default()
}
