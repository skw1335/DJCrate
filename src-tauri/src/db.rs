use rusqlite::{Connection, Result as SqlResult, params, params_from_iter};
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};

// ─── Types ────────────────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub filepath: String,
    pub filename: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    pub added_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackFilters {
    pub search: Option<String>,
    pub binary_tags: Option<Vec<String>>,
    pub spectrum_filters: Option<Vec<SpectrumFilter>>,
}

#[derive(Deserialize)]
pub struct SpectrumFilter {
    pub name: String,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

#[derive(Serialize)]
pub struct SpectrumTag {
    pub name: String,
    pub score: i64,
}

#[derive(Deserialize)]
pub struct UpdateTrackData {
    pub id: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total: i64,
    pub binary_tags: i64,
    pub spectrum_tags: i64,
}

// ─── Init ─────────────────────────────────────────────────────────────────────

pub fn init_db(user_data: &str) -> Connection {
    let path = format!("{}/djcrate.db", user_data);
    let conn = Connection::open(&path).expect("Failed to open database");

    conn.execute_batch("
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS tracks (
            id               INTEGER PRIMARY KEY AUTOINCREMENT,
            filepath         TEXT    NOT NULL UNIQUE,
            filename         TEXT,
            title            TEXT,
            artist           TEXT,
            duration         REAL,
            added_at         TEXT DEFAULT (datetime('now')),
            musicbrainz_id   TEXT,
            id_attempted     INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS binary_tags (
            id   INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS track_binary_tags (
            track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            tag_id   INTEGER NOT NULL REFERENCES binary_tags(id) ON DELETE CASCADE,
            PRIMARY KEY (track_id, tag_id)
        );

        CREATE TABLE IF NOT EXISTS spectrum_tags (
            id   INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS track_spectrum_tags (
            track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            tag_id   INTEGER NOT NULL REFERENCES spectrum_tags(id) ON DELETE CASCADE,
            score    INTEGER NOT NULL DEFAULT 5,
            PRIMARY KEY (track_id, tag_id)
        );
    ").expect("Failed to initialise schema");

    // Migrate existing databases that predate these columns
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN musicbrainz_id TEXT", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN id_attempted INTEGER NOT NULL DEFAULT 0", []);

    conn
}

// ─── Track CRUD ───────────────────────────────────────────────────────────────

pub fn insert_track(
    conn: &Connection,
    filepath: &str,
    filename: &str,
    title: Option<&str>,
    artist: Option<&str>,
    duration: Option<f64>,
) -> SqlResult<bool> {
    let rows = conn.execute(
        "INSERT OR IGNORE INTO tracks (filepath, filename, title, artist, duration)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![filepath, filename, title, artist, duration],
    )?;
    Ok(rows > 0)
}

pub fn get_tracks(conn: &Connection, filters: Option<TrackFilters>) -> Result<Vec<Track>, String> {
    let mut sql =
        "SELECT id, filepath, filename, title, artist, duration, added_at FROM tracks".to_string();
    let mut conditions: Vec<String> = Vec::new();
    let mut bind: Vec<Value> = Vec::new();

    if let Some(ref f) = filters {
        if let Some(ref q) = f.search {
            if !q.is_empty() {
                conditions.push("(title LIKE ? OR artist LIKE ?)".into());
                let pat = format!("%{}%", q);
                bind.push(Value::Text(pat.clone()));
                bind.push(Value::Text(pat));
            }
        }

        if let Some(ref tags) = f.binary_tags {
            if !tags.is_empty() {
                let ph = tags.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
                conditions.push(format!(
                    "id IN (
                        SELECT tbt.track_id
                        FROM track_binary_tags tbt
                        JOIN binary_tags bt ON tbt.tag_id = bt.id
                        WHERE bt.name IN ({ph})
                        GROUP BY tbt.track_id HAVING COUNT(*) = {}
                    )",
                    tags.len()
                ));
                for t in tags {
                    bind.push(Value::Text(t.clone()));
                }
            }
        }

        if let Some(ref sfs) = f.spectrum_filters {
            for sf in sfs {
                conditions.push(
                    "id IN (
                        SELECT tst.track_id
                        FROM track_spectrum_tags tst
                        JOIN spectrum_tags st ON tst.tag_id = st.id
                        WHERE st.name = ? AND tst.score BETWEEN ? AND ?
                    )".into(),
                );
                bind.push(Value::Text(sf.name.clone()));
                bind.push(Value::Integer(sf.min.unwrap_or(1)));
                bind.push(Value::Integer(sf.max.unwrap_or(10)));
            }
        }
    }

    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    sql.push_str(" ORDER BY added_at DESC");

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    stmt.query_map(params_from_iter(bind.iter()), |row| {
        Ok(Track {
            id:       row.get(0)?,
            filepath: row.get(1)?,
            filename: row.get(2)?,
            title:    row.get(3)?,
            artist:   row.get(4)?,
            duration: row.get(5)?,
            added_at: row.get(6)?,
        })
    })
    .and_then(|rows| rows.collect::<SqlResult<Vec<Track>>>())
    .map_err(|e| e.to_string())
}

pub fn update_track(conn: &Connection, data: UpdateTrackData) -> Result<(), String> {
    conn.execute(
        "UPDATE tracks SET title = ?1, artist = ?2 WHERE id = ?3",
        params![data.title, data.artist, data.id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn delete_track(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM tracks WHERE id = ?1", params![id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// ─── Binary tags ──────────────────────────────────────────────────────────────

pub fn get_binary_tags(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT bt.name
             FROM binary_tags bt
             JOIN track_binary_tags tbt ON bt.id = tbt.tag_id
             ORDER BY bt.name",
        )
        .map_err(|e| e.to_string())?;
    stmt.query_map([], |r| r.get(0))
        .and_then(|rows| rows.collect::<SqlResult<Vec<String>>>())
        .map_err(|e| e.to_string())
}

pub fn get_track_binary_tags(conn: &Connection, track_id: i64) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT bt.name
             FROM binary_tags bt
             JOIN track_binary_tags tbt ON bt.id = tbt.tag_id
             WHERE tbt.track_id = ?1
             ORDER BY bt.name",
        )
        .map_err(|e| e.to_string())?;
    stmt.query_map(params![track_id], |r| r.get(0))
        .and_then(|rows| rows.collect::<SqlResult<Vec<String>>>())
        .map_err(|e| e.to_string())
}

pub fn add_binary_tag(conn: &Connection, track_id: i64, name: &str) -> Result<(), String> {
    conn.execute("INSERT OR IGNORE INTO binary_tags (name) VALUES (?1)", params![name])
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO track_binary_tags (track_id, tag_id)
         SELECT ?1, id FROM binary_tags WHERE name = ?2",
        params![track_id, name],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn remove_binary_tag(conn: &Connection, track_id: i64, name: &str) -> Result<(), String> {
    conn.execute(
        "DELETE FROM track_binary_tags
         WHERE track_id = ?1
           AND tag_id = (SELECT id FROM binary_tags WHERE name = ?2)",
        params![track_id, name],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

// ─── Spectrum tags ────────────────────────────────────────────────────────────

pub fn get_spectrum_tags(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT st.name
             FROM spectrum_tags st
             JOIN track_spectrum_tags tst ON st.id = tst.tag_id
             ORDER BY st.name",
        )
        .map_err(|e| e.to_string())?;
    stmt.query_map([], |r| r.get(0))
        .and_then(|rows| rows.collect::<SqlResult<Vec<String>>>())
        .map_err(|e| e.to_string())
}

pub fn get_track_spectrum_tags(conn: &Connection, track_id: i64) -> Result<Vec<SpectrumTag>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT st.name, tst.score
             FROM spectrum_tags st
             JOIN track_spectrum_tags tst ON st.id = tst.tag_id
             WHERE tst.track_id = ?1
             ORDER BY st.name",
        )
        .map_err(|e| e.to_string())?;
    stmt.query_map(params![track_id], |r| {
        Ok(SpectrumTag { name: r.get(0)?, score: r.get(1)? })
    })
    .and_then(|rows| rows.collect::<SqlResult<Vec<SpectrumTag>>>())
    .map_err(|e| e.to_string())
}

pub fn set_spectrum_tag(
    conn: &Connection,
    track_id: i64,
    name: &str,
    score: i64,
) -> Result<(), String> {
    conn.execute("INSERT OR IGNORE INTO spectrum_tags (name) VALUES (?1)", params![name])
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO track_spectrum_tags (track_id, tag_id, score)
         SELECT ?1, id, ?3 FROM spectrum_tags WHERE name = ?2
         ON CONFLICT(track_id, tag_id) DO UPDATE SET score = excluded.score",
        params![track_id, name, score],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn remove_spectrum_tag(conn: &Connection, track_id: i64, name: &str) -> Result<(), String> {
    conn.execute(
        "DELETE FROM track_spectrum_tags
         WHERE track_id = ?1
           AND tag_id = (SELECT id FROM spectrum_tags WHERE name = ?2)",
        params![track_id, name],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

// ─── Stats ────────────────────────────────────────────────────────────────────

pub fn get_stats(conn: &Connection) -> Result<Stats, String> {
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let binary_tags: i64 = conn
        .query_row("SELECT COUNT(DISTINCT tag_id) FROM track_binary_tags", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let spectrum_tags: i64 = conn
        .query_row("SELECT COUNT(DISTINCT tag_id) FROM track_spectrum_tags", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok(Stats { total, binary_tags, spectrum_tags })
}

// ─── Identification ───────────────────────────────────────────────────────────

pub struct UnidentifiedTrack {
    pub id:       i64,
    pub filepath: String,
}

/// Tracks that have never had identification attempted.
pub fn get_unidentified_tracks(conn: &Connection) -> Result<Vec<UnidentifiedTrack>, String> {
    let mut stmt = conn
        .prepare("SELECT id, filepath FROM tracks WHERE id_attempted = 0 ORDER BY id")
        .map_err(|e| e.to_string())?;
    stmt.query_map([], |r| Ok(UnidentifiedTrack { id: r.get(0)?, filepath: r.get(1)? }))
        .and_then(|rows| rows.collect::<SqlResult<Vec<_>>>())
        .map_err(|e| e.to_string())
}

/// Reset attempt flag for all tracks without a match, then return them.
/// Used by the manual re-identify button to retry everything unmatched.
pub fn reset_and_get_unmatched(conn: &Connection) -> Result<Vec<UnidentifiedTrack>, String> {
    conn.execute(
        "UPDATE tracks SET id_attempted = 0 WHERE musicbrainz_id IS NULL",
        [],
    ).map_err(|e| e.to_string())?;
    get_unidentified_tracks(conn)
}

#[allow(dead_code)]
pub fn apply_identification(
    conn: &Connection,
    track_id: i64,
    title: &str,
    artist: &str,
    musicbrainz_id: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE tracks SET title = ?1, artist = ?2, musicbrainz_id = ?3, id_attempted = 1
         WHERE id = ?4",
        params![title, artist, musicbrainz_id, track_id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[allow(dead_code)]
pub fn mark_id_attempted(conn: &Connection, track_id: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE tracks SET id_attempted = 1 WHERE id = ?1",
        params![track_id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
