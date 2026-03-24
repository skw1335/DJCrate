use std::sync::Mutex;
use tauri::Manager;

mod commands;
mod config;
mod db;
mod scanner;

pub struct AppState {
    pub db:                   Mutex<rusqlite::Connection>,
    pub app_data:             String,
    pub db_path:              String,
    pub acoustid_api_key:     Option<String>,
    pub spotify_client_id:     Option<String>,
    pub spotify_client_secret: Option<String>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Try cwd first, then the directory the binary lives in
            if dotenvy::dotenv().is_err() {
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        dotenvy::from_path(dir.join(".env")).ok();
                    }
                }
            }

            let app_data = app
                .path()
                .app_data_dir()
                .expect("could not resolve app data dir")
                .to_string_lossy()
                .into_owned();

            std::fs::create_dir_all(&app_data).ok();

            let db_path = format!("{}/djcrate.db", app_data);
            let conn    = db::init_db(&app_data);
            let acoustid_api_key      = std::env::var("ACOUSTID_API_KEY").ok();
            let spotify_client_id     = std::env::var("SPOTIFY_CLIENT_ID").ok();
            let spotify_client_secret = std::env::var("SPOTIFY_CLIENT_SECRET").ok();

            app.manage(AppState {
                db: Mutex::new(conn),
                app_data,
                db_path,
                acoustid_api_key,
                spotify_client_id,
                spotify_client_secret,
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan_folder,
            commands::get_tracks,
            commands::update_track,
            commands::delete_track,
            commands::get_binary_tags,
            commands::get_track_binary_tags,
            commands::add_binary_tag,
            commands::remove_binary_tag,
            commands::get_spectrum_tags,
            commands::get_track_spectrum_tags,
            commands::set_spectrum_tag,
            commands::remove_spectrum_tag,
            commands::get_stats,
            commands::get_last_folder,
            commands::set_last_folder,
            commands::identify_library,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
