use crate::zoek;
use rusqlite::{named_params, params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Track {
    pub position: String,
    pub title: String,
    pub duration: String,
    pub artist: String,
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Release {
    pub id: i64,
    pub discogs_id: Option<i64>,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    pub label: String,
    pub catno: String,
    pub country: String,
    pub genres: String,
    pub styles: String,
    pub formats: String,
    pub medium: String,
    pub barcode: String,
    pub cover: Option<String>,
    pub notes: String,
    pub added_at: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Default, Debug)]
pub struct NewRelease {
    pub discogs_id: i64,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    pub label: String,
    pub catno: String,
    pub country: String,
    pub genres: String,
    pub styles: String,
    pub formats: String,
    pub medium: String,
    pub barcode: String,
    pub cover: Option<String>,
    pub notes: String,
    pub tracks: Vec<Track>,
}

const COLS: &str = "id, discogs_id, title, artist, year, label, catno, country, genres, styles, \
                    formats, medium, barcode, cover, notes, added_at";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS releases (
  id INTEGER PRIMARY KEY,
  discogs_id INTEGER UNIQUE,
  title TEXT NOT NULL,
  artist TEXT NOT NULL DEFAULT '',
  year INTEGER,
  label TEXT NOT NULL DEFAULT '',
  catno TEXT NOT NULL DEFAULT '',
  country TEXT NOT NULL DEFAULT '',
  genres TEXT NOT NULL DEFAULT '',
  styles TEXT NOT NULL DEFAULT '',
  formats TEXT NOT NULL DEFAULT '',
  medium TEXT NOT NULL DEFAULT 'CD',
  barcode TEXT NOT NULL DEFAULT '',
  cover TEXT,
  notes TEXT NOT NULL DEFAULT '',
  added_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS tracks (
  id INTEGER PRIMARY KEY,
  release_id INTEGER NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
  position TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  duration TEXT NOT NULL DEFAULT '',
  artist TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS tracks_release ON tracks(release_id);
";

pub fn setup(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("PRAGMA foreign_keys = ON;")?;
    zoek::registreer(c)?;
    c.execute_batch(SCHEMA)
}

pub fn init(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch("PRAGMA journal_mode = WAL;")?;
    setup(&c)?;
    Ok(c)
}

fn map(r: &Row) -> rusqlite::Result<Release> {
    Ok(Release {
        id: r.get(0)?,
        discogs_id: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        year: r.get(4)?,
        label: r.get(5)?,
        catno: r.get(6)?,
        country: r.get(7)?,
        genres: r.get(8)?,
        styles: r.get(9)?,
        formats: r.get(10)?,
        medium: r.get(11)?,
        barcode: r.get(12)?,
        cover: r.get(13)?,
        notes: r.get(14)?,
        added_at: r.get(15)?,
        tracks: vec![],
    })
}

fn with_tracks(c: &Connection, mut rel: Release) -> rusqlite::Result<Release> {
    let mut st = c.prepare(
        "SELECT position, title, duration, artist FROM tracks WHERE release_id = ?1 ORDER BY id",
    )?;
    rel.tracks = st
        .query_map([rel.id], |r| {
            Ok(Track {
                position: r.get(0)?,
                title: r.get(1)?,
                duration: r.get(2)?,
                artist: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rel)
}

/// Volgorde in de collectie; onbekende waarden vallen terug op artiest.
fn volgorde(sort: &str) -> &'static str {
    match sort {
        "nieuw" => "added_at DESC, id DESC",
        "titel" => "title COLLATE NOCASE, artist COLLATE NOCASE, id",
        "jaar" => "year IS NULL, year, artist COLLATE NOCASE, title COLLATE NOCASE, id",
        "jaar-af" => "year IS NULL, year DESC, artist COLLATE NOCASE, title COLLATE NOCASE, id",
        _ => "artist COLLATE NOCASE, year, title COLLATE NOCASE, id",
    }
}

pub fn list(
    c: &Connection,
    q: &str,
    medium: &str,
    sort: &str,
    limit: i64,
    offset: i64,
) -> rusqlite::Result<(Vec<Release>, i64)> {
    const W: &str = "WHERE (:medium = '' OR medium = :medium) AND (:q = '' OR past(:q, \
        concat_ws(' ', artist, title, label, year, genres, styles, formats, country, notes, \
          (SELECT group_concat(t.title || ' ' || t.artist, ' ') FROM tracks t WHERE t.release_id = releases.id)), \
        catno, barcode))";
    let total: i64 = c.query_row(
        &format!("SELECT COUNT(*) FROM releases {W}"),
        named_params! {":medium": medium, ":q": q},
        |r| r.get(0),
    )?;
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM releases {W} ORDER BY {} LIMIT :limit OFFSET :offset",
        volgorde(sort)
    ))?;
    let rows = st
        .query_map(named_params! {":medium": medium, ":q": q, ":limit": limit, ":offset": offset}, map)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok((rows, total))
}

/// Een album dat je al hebt, gevonden bij een zoekresultaat van Discogs.
#[derive(Serialize, Debug)]
pub struct InKast {
    pub id: i64,
    pub medium: String,
    /// Precies deze uitgave, of een andere uitgave van hetzelfde album.
    pub zelfde: bool,
}

/// Zoekt bij elk resultaat (Discogs-nummer, "Artiest - Titel") welke uitgaven je al hebt; de exacte eerst.
pub fn in_kast(c: &Connection, hits: &[(i64, String)]) -> rusqlite::Result<Vec<Vec<InKast>>> {
    let namen: Vec<String> = hits.iter().map(|(_, t)| zoek::vouw(t)).collect();
    let mut out: Vec<Vec<InKast>> = hits.iter().map(|_| vec![]).collect();
    let mut st = c.prepare("SELECT id, discogs_id, artist, title, medium FROM releases ORDER BY id")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (id, did): (i64, Option<i64>) = (r.get(0)?, r.get(1)?);
        let (artist, title, medium): (String, String, String) = (r.get(2)?, r.get(3)?, r.get(4)?);
        let naam = zoek::vouw(&format!("{artist} - {title}"));
        for (i, (hit, _)) in hits.iter().enumerate() {
            let zelfde = did == Some(*hit);
            if zelfde || naam == namen[i] {
                out[i].push(InKast { id, medium: medium.clone(), zelfde });
            }
        }
    }
    out.iter_mut().for_each(|v| v.sort_by_key(|k| !k.zelfde));
    Ok(out)
}

pub fn set_cover(c: &Connection, id: i64, cover: &str) -> rusqlite::Result<usize> {
    c.execute("UPDATE releases SET cover = ?2 WHERE id = ?1", params![id, cover])
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Release>> {
    let rel = c
        .query_row(&format!("SELECT {COLS} FROM releases WHERE id = ?1"), [id], map)
        .optional()?;
    rel.map(|r| with_tracks(c, r)).transpose()
}

pub fn random(c: &Connection) -> rusqlite::Result<Option<Release>> {
    let rel = c
        .query_row(&format!("SELECT {COLS} FROM releases ORDER BY RANDOM() LIMIT 1"), [], map)
        .optional()?;
    rel.map(|r| with_tracks(c, r)).transpose()
}

pub fn find_by_discogs(c: &Connection, discogs_id: i64) -> rusqlite::Result<Option<i64>> {
    c.query_row("SELECT id FROM releases WHERE discogs_id = ?1", [discogs_id], |r| r.get(0))
        .optional()
}

pub fn insert(c: &mut Connection, n: &NewRelease) -> rusqlite::Result<i64> {
    let tx = c.transaction()?;
    tx.execute(
        "INSERT INTO releases (discogs_id, title, artist, year, label, catno, country, genres, \
         styles, formats, medium, barcode, cover, notes) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            n.discogs_id, n.title, n.artist, n.year, n.label, n.catno, n.country, n.genres,
            n.styles, n.formats, n.medium, n.barcode, n.cover, n.notes
        ],
    )?;
    let id = tx.last_insert_rowid();
    insert_tracks(&tx, id, &n.tracks)?;
    tx.commit()?;
    Ok(id)
}

fn insert_tracks(c: &Connection, id: i64, tracks: &[Track]) -> rusqlite::Result<()> {
    let mut st = c.prepare_cached(
        "INSERT INTO tracks (release_id, position, title, duration, artist) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for t in tracks {
        st.execute(params![id, t.position, t.title, t.duration, t.artist])?;
    }
    Ok(())
}

/* ---------- export en import ---------- */

pub fn now(c: &Connection) -> rusqlite::Result<String> {
    c.query_row("SELECT datetime('now', 'localtime')", [], |r| r.get(0))
}

/// Alle albums met tracks, in volgorde van invoer. Een lege `media` betekent: geen filter.
pub fn all(c: &Connection, media: &[String]) -> rusqlite::Result<Vec<Release>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM releases ORDER BY id"))?;
    let rows = st.query_map([], map)?.collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .filter(|r| media.is_empty() || media.contains(&r.medium))
        .map(|r| with_tracks(c, r))
        .collect()
}

/// Zoekt hetzelfde album: op Discogs-nummer, of zonder nummer op de kenmerkende velden.
pub fn find_same(c: &Connection, r: &Release) -> rusqlite::Result<Option<i64>> {
    match r.discogs_id {
        Some(d) => find_by_discogs(c, d),
        None => c
            .query_row(
                "SELECT id FROM releases WHERE discogs_id IS NULL AND artist = ?1 AND title = ?2 \
                 AND medium = ?3 AND catno = ?4 AND barcode = ?5",
                params![r.artist, r.title, r.medium, r.catno, r.barcode],
                |x| x.get(0),
            )
            .optional(),
    }
}

/// Voegt een album uit een export toe, met behoud van de oorspronkelijke invoerdatum.
pub fn restore(c: &Connection, r: &Release) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO releases (discogs_id, title, artist, year, label, catno, country, genres, \
         styles, formats, medium, barcode, cover, notes, added_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, \
         COALESCE(NULLIF(?15, ''), datetime('now')))",
        params![
            r.discogs_id, r.title, r.artist, r.year, r.label, r.catno, r.country, r.genres,
            r.styles, r.formats, r.medium, r.barcode, r.cover, r.notes, r.added_at
        ],
    )?;
    let id = c.last_insert_rowid();
    insert_tracks(c, id, &r.tracks)?;
    Ok(id)
}

/// Overschrijft een bestaand album en geeft de vorige hoes terug. Zonder nieuwe hoes blijft de oude staan.
pub fn replace(c: &Connection, id: i64, r: &Release) -> rusqlite::Result<Option<String>> {
    let old = c.query_row("SELECT cover FROM releases WHERE id = ?1", [id], |x| x.get(0))?;
    c.execute(
        "UPDATE releases SET title = ?2, artist = ?3, year = ?4, label = ?5, catno = ?6, country = ?7, \
         genres = ?8, styles = ?9, formats = ?10, medium = ?11, barcode = ?12, \
         cover = COALESCE(?13, cover), notes = ?14, added_at = COALESCE(NULLIF(?15, ''), added_at) \
         WHERE id = ?1",
        params![
            id, r.title, r.artist, r.year, r.label, r.catno, r.country, r.genres, r.styles,
            r.formats, r.medium, r.barcode, r.cover, r.notes, r.added_at
        ],
    )?;
    c.execute("DELETE FROM tracks WHERE release_id = ?1", [id])?;
    insert_tracks(c, id, &r.tracks)?;
    Ok(old)
}

/// Geeft None terug als het item niet bestond, anders de (optionele) coverbestandsnaam.
pub fn delete(c: &Connection, id: i64) -> rusqlite::Result<Option<Option<String>>> {
    let cover: Option<Option<String>> = c
        .query_row("SELECT cover FROM releases WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    if cover.is_some() {
        c.execute("DELETE FROM releases WHERE id = ?1", [id])?;
    }
    Ok(cover)
}

pub fn update(c: &Connection, id: i64, medium: Option<&str>, notes: Option<&str>) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE releases SET medium = COALESCE(?2, medium), notes = COALESCE(?3, notes) WHERE id = ?1",
        params![id, medium, notes],
    )
}
