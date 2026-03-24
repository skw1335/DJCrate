use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use std::time::{Duration, Instant};

use crate::Error;

// ─── Auth ─────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in:   u64,
}

pub struct SpotifyClient {
    http:          reqwest::Client,
    client_id:     String,
    client_secret: String,
    token:         Option<String>,
    token_expiry:  Option<Instant>,
}

impl SpotifyClient {
    pub fn new(client_id: String, client_secret: String) -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent("DJCrate/0.1")
                .build()
                .expect("http client"),
            client_id,
            client_secret,
            token: None,
            token_expiry: None,
        }
    }

    async fn token(&mut self) -> Result<&str, Error> {
        let needs_refresh = self
            .token_expiry
            .map(|e| Instant::now() >= e)
            .unwrap_or(true);

        if needs_refresh {
            let creds = STANDARD.encode(format!("{}:{}", self.client_id, self.client_secret));
            let resp: TokenResponse = self
                .http
                .post("https://accounts.spotify.com/api/token")
                .header("Authorization", format!("Basic {creds}"))
                .form(&[("grant_type", "client_credentials")])
                .send()
                .await?
                .json()
                .await?;

            // Refresh 60s before actual expiry to be safe
            let ttl = Duration::from_secs(resp.expires_in.saturating_sub(60));
            self.token        = Some(resp.access_token);
            self.token_expiry = Some(Instant::now() + ttl);
        }

        Ok(self.token.as_deref().unwrap())
    }
}

// ─── Search ───────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct SearchResponse {
    tracks: TrackPage,
}

#[derive(Deserialize)]
struct TrackPage {
    items: Vec<SpotifyTrack>,
}

#[derive(Deserialize)]
struct SpotifyTrack {
    name:    String,
    artists: Vec<SpotifyArtist>,
}

#[derive(Deserialize)]
struct SpotifyArtist {
    name: String,
}

pub struct SpotifyMatch {
    pub title:  String,
    pub artist: String,
}

/// Search Spotify for a track by artist + title.
/// Returns the top result or `None` if nothing found.
pub async fn search(
    client: &mut SpotifyClient,
    artist: &str,
    title:  &str,
) -> Result<Option<SpotifyMatch>, Error> {
    let token = client.token().await?.to_owned();

    let query = format!("artist:{artist} track:{title}");
    let resp: SearchResponse = client
        .http
        .get("https://api.spotify.com/v1/search")
        .header("Authorization", format!("Bearer {token}"))
        .query(&[("q", &query), ("type", &"track".to_string()), ("limit", &"1".to_string())])
        .send()
        .await?
        .json()
        .await?;

    Ok(resp.tracks.items.into_iter().next().map(|t| SpotifyMatch {
        title:  t.name,
        artist: t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
    }))
}
