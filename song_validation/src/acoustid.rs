use serde::Deserialize;
use crate::Error;

const URL: &str = "https://api.acoustid.org/v2/lookup";

#[derive(Deserialize, Debug)]
struct Response {
    status:  String,
    results: Option<Vec<AcoustIdResult>>,
    error:   Option<AcoustIdError>,
}

#[derive(Deserialize, Debug)]
struct AcoustIdError {
    message: String,
}

#[derive(Deserialize, Debug)]
struct AcoustIdResult {
    score:      f64,
    recordings: Option<Vec<Recording>>,
}

#[derive(Deserialize, Debug)]
struct Recording {
    id:      String,
    title:   Option<String>,
    artists: Option<Vec<Artist>>,
}

#[derive(Deserialize, Debug)]
struct Artist {
    name: String,
}

pub struct Match {
    pub title:             String,
    pub artist:            String,
    pub score:             f64,
    pub musicbrainz_id:    String,
}

pub async fn lookup(
    client:      &reqwest::Client,
    api_key:     &str,
    fingerprint: &str,
    duration:    u32,
) -> Result<Vec<Match>, Error> {
    let resp: Response = client
        .get(URL)
        .query(&[
            ("client",       api_key),
            ("fingerprint",  fingerprint),
            ("duration",     &duration.to_string()),
            ("meta",         "recordings"),
        ])
        .send()
        .await?
        .json()
        .await?;

    if resp.status != "ok" {
        let msg = resp.error.map(|e| e.message).unwrap_or_else(|| resp.status);
        return Err(Error::AcoustId(msg));
    }

    let mut matches = Vec::new();

    for result in resp.results.unwrap_or_default() {
        for rec in result.recordings.unwrap_or_default() {
            let title  = match rec.title  { Some(t) => t, None => continue };
            let artist = rec.artists
                .unwrap_or_default()
                .into_iter()
                .map(|a| a.name)
                .collect::<Vec<_>>()
                .join(", ");

            if artist.is_empty() { continue; }

            matches.push(Match {
                title,
                artist,
                score: result.score,
                musicbrainz_id: rec.id,
            });
        }
    }

    // best match first
    matches.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    Ok(matches)
}
