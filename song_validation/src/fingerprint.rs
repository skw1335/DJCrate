use std::path::Path;
use std::process::Command;

use crate::Error;

pub fn parse_filename(path: &Path) -> (Option<String>, String) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let parts: Vec<&str> = stem.split(" - ").collect();
    match parts.len() {
        1 => (None, parts[0].trim().to_string()),
        2 => (Some(parts[0].trim().to_string()), parts[1].trim().to_string()),
        n => (Some(parts[n - 2].trim().to_string()), parts[n - 1].trim().to_string()),
    }
}

pub struct Fingerprint {
    pub value:    String,
    pub duration: u32,
}

pub fn generate(path: &Path) -> Result<Fingerprint, Error> {
    let out = Command::new("fpcalc")
        .args(["-json", &path.to_string_lossy()])
        .output()
        .map_err(|_| Error::FpcalcNotFound)?;

    if !out.status.success() {
        return Err(Error::FingerprintFailed);
    }

    let json: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| Error::FingerprintFailed)?;

    let value = json["fingerprint"]
        .as_str()
        .ok_or(Error::FingerprintFailed)?
        .to_string();

    let duration = json["duration"]
        .as_f64()
        .ok_or(Error::FingerprintFailed)? as u32;

    Ok(Fingerprint { value, duration })
}
