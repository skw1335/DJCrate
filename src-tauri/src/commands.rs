use rusqlite;
use serde::Serialize;
use tauri::{Emitter, State};

use crate::{config, db, scanner, AppState};

// ─── Identification ───────────────────────────────────────────────────────────

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IdentifyResult {
    pub total:    usize,
    pub matched:  u32,
    pub no_match: u32,
    pub errors:   u32,
}

fn spawn_identification(
    app:                   tauri::AppHandle,
    tracks:                Vec<db::UnidentifiedTrack>,
    acoustid_api_key:      Option<String>,
    db_path:               String,
    spotify_client_id:     Option<String>,
    spotify_client_secret: Option<String>,
) {
    tauri::async_runtime::spawn(async move {
        let total        = tracks.len();
        let mut matched  = 0u32;
        let mut no_match = 0u32;
        let mut errors   = 0u32;
        let mut updates: Vec<(i64, String, String, String)> = Vec::new();
        let mut attempted: Vec<i64> = Vec::new();

        let http = match reqwest::Client::builder().user_agent("DJCrate/0.1").build() {
            Ok(c)  => c,
            Err(_) => { let _ = app.emit("identify-complete", IdentifyResult { total, matched: 0, no_match: 0, errors: total as u32 }); return; }
        };

        let mut spotify = match (spotify_client_id, spotify_client_secret) {
            (Some(id), Some(secret)) => Some(song_validation::spotify::SpotifyClient::new(id, secret)),
            _ => None,
        };

        for track in &tracks {
            let filepath      = track.filepath.clone();
            let acoustid_key  = acoustid_api_key.clone();

            // Step 1: AcoustID fingerprint (if API key configured)
            let acoustid_match = if let Some(key) = acoustid_key {
                let fp = tokio::task::spawn_blocking(move || {
                    song_validation::fingerprint::generate(std::path::Path::new(&filepath))
                }).await;
                match fp {
                    Ok(Ok(fp)) => song_validation::acoustid::lookup(&http, &key, &fp.value, fp.duration)
                        .await
                        .ok()
                        .and_then(|mut v| v.drain(..).next())
                        .filter(|m| m.score >= 0.7),
                    _ => None,
                }
            } else {
                None
            };

            let candidates = acoustid_match.map(|m| (m.title, m.artist));

            // Step 2: Spotify fallback if AcoustID found nothing
            let result = if let Some((title, artist)) = candidates {
                eprintln!("[identify] acoustid: {} — {}", artist, title);
                Some((title, artist))
            } else {
                let path = std::path::Path::new(&track.filepath);
                let (parsed_artist, parsed_title) = song_validation::fingerprint::parse_filename(path);
                match (&mut spotify, &parsed_artist) {
                    (Some(sp), Some(artist)) => {
                        match song_validation::spotify::search(sp, artist, &parsed_title).await {
                            Ok(Some(s)) => {
                                eprintln!("[identify] spotify: {} — {}", s.artist, s.title);
                                Some((s.title, s.artist))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                }
            };

            if let Some((title, artist)) = result {
                updates.push((track.id, title, artist, String::new()));
                matched += 1;
            } else {
                eprintln!("[identify] no match: {}", track.filepath);
                no_match += 1;
                attempted.push(track.id);
            }
        }

        // Write everything in one transaction
        if let Ok(conn) = rusqlite::Connection::open(&db_path) {
            let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
            if let Ok(mut tx) = conn.unchecked_transaction() {
                for (id, title, artist, mbid) in &updates {
                    let _ = tx.execute(
                        "UPDATE tracks SET title=?1, artist=?2, musicbrainz_id=?3, id_attempted=1 WHERE id=?4",
                        rusqlite::params![title, artist, mbid, id],
                    );
                }
                for id in &attempted {
                    let _ = tx.execute("UPDATE tracks SET id_attempted=1 WHERE id=?1", rusqlite::params![id]);
                }
                let _ = tx.commit();
            }
        }

        let _ = app.emit("identify-complete", IdentifyResult { total, matched, no_match, errors });
    });
}

/// Manual trigger — resets attempt flag for unmatched tracks and re-runs.
#[tauri::command]
pub fn identify_library(
    app:   tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let tracks = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        db::reset_and_get_unmatched(&conn)?
    };

    let total = tracks.len();
    if total == 0 {
        return Ok(0);
    }

    spawn_identification(
        app, tracks,
        state.acoustid_api_key.clone(),
        state.db_path.clone(),
        state.spotify_client_id.clone(),
        state.spotify_client_secret.clone(),
    );
    Ok(total)
}

#[tauri::command]
pub fn scan_folder(
    folder_path: String,
    app:   tauri::AppHandle,
    state: State<AppState>,
) -> Result<scanner::ScanResult, String> {
    let result = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        scanner::scan_folder(&folder_path, &conn)
    };

    // Auto-identify new tracks in the background
    if let Ok(conn) = state.db.lock() {
        if let Ok(tracks) = db::get_unidentified_tracks(&conn) {
            if !tracks.is_empty() {
                spawn_identification(
                    app, tracks,
                    state.acoustid_api_key.clone(),
                    state.db_path.clone(),
                    state.spotify_client_id.clone(),
                    state.spotify_client_secret.clone(),
                );
            }
        }
    }

    Ok(result)
}

#[tauri::command]
pub fn get_tracks(
    filters: Option<db::TrackFilters>,
    state: State<AppState>,
) -> Result<Vec<db::Track>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_tracks(&conn, filters)
}

#[tauri::command]
pub fn update_track(data: db::UpdateTrackData, state: State<AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::update_track(&conn, data)
}

#[tauri::command]
pub fn delete_track(id: i64, state: State<AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::delete_track(&conn, id)
}

#[tauri::command]
pub fn get_binary_tags(state: State<AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_binary_tags(&conn)
}

#[tauri::command]
pub fn get_track_binary_tags(track_id: i64, state: State<AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_track_binary_tags(&conn, track_id)
}

#[tauri::command]
pub fn add_binary_tag(track_id: i64, name: String, state: State<AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::add_binary_tag(&conn, track_id, &name)
}

#[tauri::command]
pub fn remove_binary_tag(track_id: i64, name: String, state: State<AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::remove_binary_tag(&conn, track_id, &name)
}

#[tauri::command]
pub fn get_spectrum_tags(state: State<AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_spectrum_tags(&conn)
}

#[tauri::command]
pub fn get_track_spectrum_tags(
    track_id: i64,
    state: State<AppState>,
) -> Result<Vec<db::SpectrumTag>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_track_spectrum_tags(&conn, track_id)
}

#[tauri::command]
pub fn set_spectrum_tag(
    track_id: i64,
    name: String,
    score: i64,
    state: State<AppState>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::set_spectrum_tag(&conn, track_id, &name, score)
}

#[tauri::command]
pub fn remove_spectrum_tag(
    track_id: i64,
    name: String,
    state: State<AppState>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::remove_spectrum_tag(&conn, track_id, &name)
}

#[tauri::command]
pub fn get_stats(state: State<AppState>) -> Result<db::Stats, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_stats(&conn)
}

#[tauri::command]
pub fn get_last_folder(state: State<AppState>) -> Result<Option<String>, String> {
    Ok(config::get_last_folder(&state.app_data))
}

#[tauri::command]
pub fn set_last_folder(folder: String, state: State<AppState>) -> Result<(), String> {
    config::set_last_folder(&state.app_data, folder);
    Ok(())
}
