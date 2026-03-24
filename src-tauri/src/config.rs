use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize, Default)]
struct AppConfig {
    last_folder: Option<String>,
}

fn config_path(app_data: &str) -> PathBuf {
    PathBuf::from(app_data).join("config.json")
}

fn read_config(app_data: &str) -> AppConfig {
    fs::read_to_string(config_path(app_data))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_config(app_data: &str, cfg: &AppConfig) {
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(config_path(app_data), json);
    }
}

pub fn get_last_folder(app_data: &str) -> Option<String> {
    read_config(app_data).last_folder
}

pub fn set_last_folder(app_data: &str, folder: String) {
    let mut cfg = read_config(app_data);
    cfg.last_folder = Some(folder);
    write_config(app_data, &cfg);
}
