pub mod acoustid;
pub mod fingerprint;
pub mod spotify;

use std::path::Path;

// ─── Errors ───────────────────────────────────────────────────────────────────

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("fpcalc not found — install libchromaprint-tools")]
    FpcalcNotFound,

    #[error("fingerprint generation failed")]
    FingerprintFailed,

    #[error("http: {0}")]
    Http(#[from] reqwest::Error),

    #[error("acoustid error: {0}")]
    AcoustId(String),
}

// ─── Public types ─────────────────────────────────────────────────────────────

/// A candidate match returned by the identification pipeline.
#[derive(Debug, Clone)]
pub struct Match {
    /// Canonical track title from MusicBrainz.
    pub title: String,
    /// Canonical artist name(s).
    pub artist: String,
    /// AcoustID confidence score (0.0 – 1.0).
    pub score: f64,
    /// MusicBrainz recording ID.
    pub musicbrainz_id: String,
}

// ─── Entry point ──────────────────────────────────────────────────────────────

/// Fingerprint an audio file and return ranked candidate matches.
///
/// `api_key` is your AcoustID client API key from <https://acoustid.org/api-key>.
/// Returns an empty `Vec` if no matches are found.
pub async fn identify(path: &Path, api_key: &str) -> Result<Vec<Match>, Error> {
    let fp = fingerprint::generate(path)?;

    let client = reqwest::Client::builder()
        .user_agent("song_validation/0.1 ( https://github.com/your/repo )")
        .build()?;

    let raw = acoustid::lookup(&client, api_key, &fp.value, fp.duration).await?;

    Ok(raw
        .into_iter()
        .map(|m| Match {
            title:          m.title,
            artist:         m.artist,
            score:          m.score,
            musicbrainz_id: m.musicbrainz_id,
        })
        .collect())
}
