use lofty::prelude::*;
use lofty::probe::Probe;
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;
use walkdir::WalkDir;

use crate::db;

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "aiff", "ogg", "m4a", "aac"];

#[derive(Serialize)]
pub struct ScanResult {
    pub added: u32,
    pub skipped: u32,
    pub errors: Vec<ScanError>,
}

#[derive(Serialize)]
pub struct ScanError {
    pub file: String,
    pub error: String,
}

pub fn scan_folder(folder_path: &str, conn: &Connection) -> ScanResult {
    let mut added   = 0u32;
    let mut skipped = 0u32;
    let mut errors  = Vec::new();

    let entries: Vec<_> = WalkDir::new(folder_path)
        .follow_links(false)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            if !e.file_type().is_file() { return false; }
            let ext = e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            AUDIO_EXTENSIONS.contains(&ext.as_str())
        })
        .collect();

    for entry in &entries {
        match process_file(entry.path(), conn) {
            Ok(true)  => added   += 1,
            Ok(false) => skipped += 1,
            Err(e)    => errors.push(ScanError {
                file:  entry.path().to_string_lossy().into_owned(),
                error: e,
            }),
        }
    }

    ScanResult { added, skipped, errors }
}

fn parse_filename(path: &Path) -> (Option<String>, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let parts: Vec<&str> = stem.split(" - ").collect();

    match parts.len() {
        1 => (None, parts[0].trim().to_string()),
        2 => (
            Some(parts[0].trim().to_string()),
            parts[1].trim().to_string(),
        ),
        // 3+ parts: last = title, second-to-last = artist, rest = channel prefix (discard)
        n => (
            Some(parts[n - 2].trim().to_string()),
            parts[n - 1].trim().to_string(),
        ),
    }
}

struct Metadata {
    title:    Option<String>,
    artist:   Option<String>,
    duration: f64,
}

fn read_metadata(path: &Path) -> Option<Metadata> {
    let tagged = Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let tag    = tagged.primary_tag().or_else(|| tagged.first_tag());
    Some(Metadata {
        title:    tag.and_then(|t| t.title().map(|s| s.to_string())),
        artist:   tag.and_then(|t| t.artist().map(|s| s.to_string())),
        duration: tagged.properties().duration().as_secs_f64(),
    })
}

fn process_file(path: &Path, conn: &Connection) -> Result<bool, String> {
    let filepath = path.to_string_lossy().into_owned();
    let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("").to_string();

    let meta = read_metadata(path);
    let mut title:    Option<String> = meta.as_ref().and_then(|m| m.title.clone());
    let mut artist:   Option<String> = meta.as_ref().and_then(|m| m.artist.clone());
    let     duration: Option<f64>   = meta.as_ref().map(|m| m.duration);

    let (fb_artist, fb_title) = parse_filename(path);
    if title.is_none()  { title  = Some(fb_title); }
    if artist.is_none() { artist = fb_artist; }

    db::insert_track(conn, &filepath, &filename, title.as_deref(), artist.as_deref(), duration)
        .map_err(|e| e.to_string())
}
