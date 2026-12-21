use crate::{apple, migratie, wiki::Wikipedia, zoek};
use rusqlite::{named_params, params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Default, Debug, utoipa::ToSchema)]
#[serde(default)]
pub struct Track {
    #[serde(skip)]
    pub id: i64,
    pub position: String,
    pub title: String,
    pub duration: String,
    pub artist: String,
    /// Dit nummer op Apple Music; ontbreekt als het niet is gevonden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple: Option<AppleNummer>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, utoipa::ToSchema)]
#[serde(default)]
pub struct AppleNummer {
    pub id: i64,
    pub album_id: i64,
    #[serde(skip_deserializing)]
    pub url: String,
}

/// Het Discogs-nummer van "Various", bij verzamelalbums.
pub const VARIOUS: i64 = 194;

/// Een artiest van Discogs, op zijn Discogs-nummer.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq, utoipa::ToSchema)]
#[serde(default)]
pub struct Artiest {
    pub id: i64,
    pub naam: String,
}

/// Wat er op Apple Music bij een album is gevonden.
#[derive(Serialize, Deserialize, Clone, Default, Debug, utoipa::ToSchema)]
#[serde(default)]
pub struct AppleAlbum {
    /// `gevonden`, `controleren` (een voorstel) of `niets`; losse nummers kunnen ook bij `niets` gevonden zijn.
    pub stand: String,
    pub album_id: Option<i64>,
    pub titel: String,
    pub artiest: String,
    pub land: String,
    /// Door jou gekozen of bevestigd.
    pub handmatig: bool,
    /// De nummers die op het album ontbraken zijn ook los gezocht.
    pub los_gezocht: bool,
    #[serde(skip_deserializing)]
    pub url: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, utoipa::ToSchema)]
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
    /// De artiesten volgens Discogs, in hun volgorde. Ontbreekt in lijsten, en zolang ze nog niet bekend zijn.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artiesten: Vec<Artiest>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Ontbreekt in lijsten, en zolang het album nog niet is opgezocht.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple: Option<AppleAlbum>,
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
    pub artiesten: Vec<Artiest>,
    pub tracks: Vec<Track>,
}

const COLS: &str = "id, discogs_id, title, artist, year, label, catno, country, genres, styles, \
                    formats, medium, barcode, cover, notes, added_at";

/// Maakt een lege database in het geheugen klaar voor een test.
#[cfg(test)]
pub fn setup(c: &Connection) -> Result<(), String> {
    zoek::registreer(c).map_err(|e| e.to_string())?;
    migratie::migreer(c, None)
}

/// Opent de database en werkt de structuur zo nodig bij; de kopie van vóór een migratie komt in `kopieen`.
pub fn init(path: &Path, kopieen: &Path) -> Result<Connection, String> {
    let open = || -> rusqlite::Result<Connection> {
        let c = Connection::open(path)?;
        c.execute_batch("PRAGMA journal_mode = WAL;")?;
        zoek::registreer(&c)?;
        Ok(c)
    };
    let c = open().map_err(|e| format!("database {} openen mislukt: {e}", path.display()))?;
    migratie::migreer(&c, Some(kopieen))?;
    Ok(c)
}

/// Controleert of de database antwoord geeft en geeft het versienummer van de structuur.
pub fn controle(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT (SELECT id FROM releases LIMIT 1), (SELECT id FROM tracks LIMIT 1)", [], |_| Ok(()))?;
    migratie::versie(c)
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
        artiesten: vec![],
        tracks: vec![],
        apple: None,
    })
}

fn with_tracks(c: &Connection, mut rel: Release) -> rusqlite::Result<Release> {
    let mut st = c.prepare_cached(
        "SELECT a.discogs_id, a.naam FROM release_artiesten r JOIN artiesten a ON a.discogs_id = r.artiest_id \
         WHERE r.release_id = ?1 ORDER BY r.plek",
    )?;
    rel.artiesten =
        st.query_map([rel.id], |r| Ok(Artiest { id: r.get(0)?, naam: r.get(1)? }))?.collect::<Result<Vec<_>, _>>()?;
    rel.apple = c
        .query_row(
            "SELECT stand, album_id, titel, artiest, land, handmatig, los_gezocht FROM apple_albums WHERE release_id = ?1",
            [rel.id],
            |r| {
                let (album_id, land): (Option<i64>, String) = (r.get(1)?, r.get(4)?);
                Ok(AppleAlbum {
                    stand: r.get(0)?,
                    titel: r.get(2)?,
                    artiest: r.get(3)?,
                    handmatig: r.get(5)?,
                    los_gezocht: r.get(6)?,
                    url: album_id.map(|a| apple_url(&land, a, None)),
                    album_id,
                    land,
                })
            },
        )
        .optional()?;
    let land = rel.apple.as_ref().map_or("", |a| &a.land);
    let mut st = c.prepare(
        "SELECT t.id, position, title, duration, artist, apple_id, album_id \
         FROM tracks t LEFT JOIN apple_tracks a ON a.track_id = t.id WHERE release_id = ?1 ORDER BY t.id",
    )?;
    rel.tracks = st
        .query_map([rel.id], |r| {
            let nummer: Option<i64> = r.get(5)?;
            Ok(Track {
                id: r.get(0)?,
                position: r.get(1)?,
                title: r.get(2)?,
                duration: r.get(3)?,
                artist: r.get(4)?,
                apple: match nummer.filter(|_| !land.is_empty()) {
                    Some(id) => {
                        let album_id = r.get(6)?;
                        Some(AppleNummer { id, album_id, url: apple_url(land, album_id, Some(id)) })
                    }
                    None => None,
                },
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
#[derive(Serialize, Debug, utoipa::ToSchema)]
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
    zet_artiesten(&tx, id, &n.artiesten)?;
    insert_tracks(&tx, id, &n.tracks)?;
    tx.commit()?;
    Ok(id)
}

/// Legt vast welke artiesten op een album staan, en werkt hun naam bij. Een lege lijst laat staan wat er al was.
pub fn zet_artiesten(c: &Connection, id: i64, artiesten: &[Artiest]) -> rusqlite::Result<()> {
    let geldig: Vec<&Artiest> = artiesten.iter().filter(|a| a.id > 0 && !a.naam.trim().is_empty()).collect();
    if geldig.is_empty() {
        return Ok(());
    }
    c.execute("DELETE FROM release_artiesten WHERE release_id = ?1", [id])?;
    let mut naam = c.prepare_cached(
        "INSERT INTO artiesten (discogs_id, naam) VALUES (?1, ?2) ON CONFLICT (discogs_id) DO UPDATE SET naam = excluded.naam",
    )?;
    let mut op = c.prepare_cached("INSERT INTO release_artiesten (release_id, plek, artiest_id) VALUES (?1, ?2, ?3)")?;
    for (plek, a) in geldig.into_iter().enumerate() {
        naam.execute(params![a.id, a.naam.trim()])?;
        op.execute(params![id, plek as i64, a.id])?;
    }
    Ok(())
}

fn insert_tracks(c: &Connection, id: i64, tracks: &[Track]) -> rusqlite::Result<()> {
    let mut st = c.prepare_cached(
        "INSERT INTO tracks (release_id, position, title, duration, artist) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for t in tracks {
        let track = st.insert(params![id, t.position, t.title, t.duration, t.artist])?;
        if let Some(a) = t.apple.as_ref().filter(|a| apple::bruikbaar_nummer(a)) {
            apple_nummer(c, track, a.id, a.album_id)?;
        }
    }
    Ok(())
}

/// Artiest, artikel op Wikipedia en albums.
pub type ArtiestMetAlbums = (Artiest, Option<Wikipedia>, Vec<Release>);

/// Een artiest met zijn artikel op Wikipedia en zijn albums in de collectie, het oudste eerst; `None` als de artiest
/// onbekend is.
pub fn artiest(c: &Connection, id: i64) -> rusqlite::Result<Option<ArtiestMetAlbums>> {
    let Some((a, w)) = c
        .query_row("SELECT discogs_id, naam, wiki_taal, wiki_titel, wiki_tekst FROM artiesten WHERE discogs_id = ?1", [id], |r| {
            let (taal, titel, tekst): (String, String, String) = (r.get(2)?, r.get(3)?, r.get(4)?);
            let w = (!taal.is_empty()).then(|| Wikipedia::nieuw(taal, titel, tekst));
            Ok((Artiest { id: r.get(0)?, naam: r.get(1)? }, w))
        })
        .optional()?
    else {
        return Ok(None);
    };
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM releases WHERE id IN (SELECT release_id FROM release_artiesten WHERE artiest_id = ?1) \
         ORDER BY year IS NULL, year, title COLLATE NOCASE, id"
    ))?;
    let albums = st.query_map([id], map)?.collect::<Result<Vec<_>, _>>()?;
    Ok(Some((a, w, albums)))
}

/// De volgende artiest om op te zoeken bij Wikipedia: nooit gezocht, of langer dan 90 dagen geleden. Alleen artiesten met
/// albums in de collectie, en nooit "Various".
pub fn wiki_volgende(c: &Connection, willekeurig: bool) -> rusqlite::Result<Option<i64>> {
    let volgorde = if willekeurig { "RANDOM()" } else { "wiki_gezocht IS NOT NULL, wiki_gezocht, discogs_id" };
    c.query_row(
        &format!(
            "SELECT discogs_id FROM artiesten WHERE discogs_id <> {VARIOUS} \
             AND (wiki_gezocht IS NULL OR wiki_gezocht < datetime('now', '-90 days')) \
             AND EXISTS (SELECT 1 FROM release_artiesten WHERE artiest_id = discogs_id) ORDER BY {volgorde} LIMIT 1"
        ),
        [],
        |r| r.get(0),
    )
    .optional()
}

/// Bewaart wat er op Wikipedia is gevonden; `None`: geen artikel.
pub fn wiki_bewaar(c: &Connection, id: i64, w: Option<&Wikipedia>) -> rusqlite::Result<usize> {
    let (taal, titel, tekst) = w.map_or(("", "", ""), |w| (w.taal.as_str(), w.titel.as_str(), w.tekst.as_str()));
    c.execute(
        "UPDATE artiesten SET wiki_gezocht = datetime('now'), wiki_taal = ?2, wiki_titel = ?3, wiki_tekst = ?4 WHERE discogs_id = ?1",
        params![id, taal, titel, tekst],
    )
}

/// Het volgende album met een Discogs-nummer waarvan de artiesten nog niet bekend zijn, het nieuwste eerst.
pub fn artiesten_volgende(c: &Connection, willekeurig: bool) -> rusqlite::Result<Option<(i64, i64)>> {
    let volgorde = if willekeurig { "RANDOM()" } else { "id DESC" };
    c.query_row(
        &format!(
            "SELECT id, discogs_id FROM releases WHERE discogs_id IS NOT NULL \
             AND id NOT IN (SELECT release_id FROM release_artiesten) AND id NOT IN (SELECT release_id FROM artiesten_onbekend) \
             ORDER BY {volgorde} LIMIT 1"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Bewaart de artiesten die bij Discogs zijn opgehaald. Zonder bruikbare artiesten wordt het album niet nog eens gevraagd.
/// Is het album intussen verwijderd, al aangevuld, of heeft SQLite het nummer aan een ander album gegeven, dan verandert er
/// niets.
pub fn artiesten_aangevuld(c: &mut Connection, id: i64, discogs_id: i64, artiesten: &[Artiest]) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let open: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM releases WHERE id = ?1 AND discogs_id = ?2 \
         AND id NOT IN (SELECT release_id FROM release_artiesten))",
        params![id, discogs_id],
        |r| r.get(0),
    )?;
    if !open {
        return Ok(());
    }
    zet_artiesten(&tx, id, artiesten)?;
    tx.execute(
        "INSERT OR IGNORE INTO artiesten_onbekend (release_id) \
         SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM release_artiesten WHERE release_id = ?1)",
        [id],
    )?;
    tx.commit()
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
    zet_artiesten(c, id, &r.artiesten)?;
    insert_tracks(c, id, &r.tracks)?;
    apple_uit_export(c, id, r)?;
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
    zet_artiesten(c, id, &r.artiesten)?;
    c.execute("DELETE FROM tracks WHERE release_id = ?1", [id])?;
    insert_tracks(c, id, &r.tracks)?;
    apple_uit_export(c, id, r)?;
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

/* ---------- Apple Music ---------- */

pub fn apple_url(land: &str, album: i64, nummer: Option<i64>) -> String {
    let basis = format!("https://music.apple.com/{land}/album/{album}");
    nummer.map_or(basis.clone(), |n| format!("{basis}?i={n}"))
}

/// Uitkomst van het opzoeken van één album.
#[derive(Default)]
pub struct Koppeling {
    pub stand: &'static str,
    /// ID, titel en artiest op Apple Music.
    pub album: Option<(i64, String, String)>,
    /// Eigen nummer, nummer bij Apple, album bij Apple.
    pub nummers: Vec<(i64, i64, i64)>,
    pub handmatig: bool,
}

/// Het volgende album om op te zoeken, het nieuwste eerst. `true`: het album zelf; `false`: alleen de ontbrekende nummers.
pub fn apple_volgende(c: &Connection, willekeurig: bool) -> rusqlite::Result<Option<(Release, bool)>> {
    for (nieuw, waar) in [
        (true, "id NOT IN (SELECT release_id FROM apple_albums)"),
        (false, "id IN (SELECT release_id FROM apple_albums WHERE los_gezocht = 0 AND stand <> 'controleren')"),
    ] {
        let volgorde = if willekeurig { "RANDOM()" } else { "id DESC" };
        let id: Option<i64> =
            c.query_row(&format!("SELECT id FROM releases WHERE {waar} ORDER BY {volgorde} LIMIT 1"), [], |r| r.get(0)).optional()?;
        if let Some(r) = id.map(|i| get(c, i)).transpose()?.flatten() {
            return Ok(Some((r, nieuw)));
        }
    }
    Ok(None)
}

/// Is dit nog hetzelfde album, met dezelfde koppeling, als toen `r` werd gelezen? Opzoeken duurt lang: intussen kun je zelf
/// iets hebben gekozen, of het album hebben verwijderd, waarna SQLite het nummer aan een ander album kan geven.
pub fn apple_ongewijzigd(c: &Connection, r: &Release) -> rusqlite::Result<bool> {
    let Some(nu) = get(c, r.id)? else { return Ok(false) };
    let koppeling = |r: &Release| r.apple.as_ref().map(|a| (a.stand.clone(), a.album_id, a.handmatig, a.los_gezocht));
    Ok(nu.discogs_id == r.discogs_id
        && nu.artist == r.artist
        && nu.title == r.title
        && nu.barcode == r.barcode
        && koppeling(&nu) == koppeling(r)
        && nu.tracks.len() == r.tracks.len()
        && nu.tracks.iter().zip(&r.tracks).all(|(a, b)| {
            a.id == b.id && a.title == b.title && a.artist == b.artist && a.duration == b.duration
        }))
}

/// Bewaart een uitkomst. Zonder `vervang` blijft staan wat er intussen al is gekozen. Is het album of een nummer
/// intussen verdwenen, dan verandert er niets en komt het vanzelf opnieuw aan de beurt.
pub fn apple_bewaar(c: &mut Connection, id: i64, land: &str, k: &Koppeling, vervang: bool) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let klopt: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM releases WHERE id = ?1)", [id], |r| r.get(0))?;
    let bezet: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM apple_albums WHERE release_id = ?1)", [id], |r| r.get(0))?;
    if !klopt || (bezet && !vervang) {
        return Ok(());
    }
    apple_wis(&tx, id)?;
    let (album, titel, artiest) = k.album.as_ref().map_or((None, "", ""), |(i, t, a)| (Some(i), t, a));
    tx.execute(
        "INSERT INTO apple_albums (release_id, stand, album_id, titel, artiest, land, handmatig) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, k.stand, album, titel, artiest, land, k.handmatig],
    )?;
    for (track, nummer, album) in &k.nummers {
        if apple_nummer(&tx, *track, *nummer, *album)? == 0 {
            return Ok(());
        }
    }
    tx.commit()
}

/// Geeft 0 terug als het eigen nummer niet meer bestaat.
pub fn apple_nummer(c: &Connection, track: i64, nummer: i64, album: i64) -> rusqlite::Result<usize> {
    c.execute(
        "INSERT OR REPLACE INTO apple_tracks (track_id, apple_id, album_id) SELECT id, ?2, ?3 FROM tracks WHERE id = ?1",
        params![track, nummer, album],
    )
}

pub fn apple_los_gezocht(c: &Connection, id: i64) -> rusqlite::Result<usize> {
    c.execute("UPDATE apple_albums SET los_gezocht = 1 WHERE release_id = ?1", [id])
}

pub fn apple_bevestig(c: &Connection, id: i64) -> rusqlite::Result<usize> {
    c.execute("UPDATE apple_albums SET stand = 'gevonden', handmatig = 1 WHERE release_id = ?1", [id])
}

/// Vergeet de koppeling; het album komt daarna opnieuw aan de beurt.
pub fn apple_wis(c: &Connection, id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM apple_tracks WHERE track_id IN (SELECT id FROM tracks WHERE release_id = ?1)", [id])?;
    c.execute("DELETE FROM apple_albums WHERE release_id = ?1", [id])?;
    Ok(())
}

fn apple_uit_export(c: &Connection, id: i64, r: &Release) -> rusqlite::Result<()> {
    let Some(a) = r.apple.as_ref().filter(|a| apple::bruikbaar(a)) else { return apple_wis(c, id) };
    c.execute(
        "INSERT OR REPLACE INTO apple_albums (release_id, stand, album_id, titel, artiest, land, handmatig, los_gezocht) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, a.stand, a.album_id, a.titel, a.artiest, a.land, a.handmatig, a.los_gezocht],
    )?;
    Ok(())
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct AppleTelling {
    albums: i64,
    gevonden: i64,
    controleren: i64,
    niets: i64,
    nummers: i64,
    nummers_gevonden: i64,
    /// Albums waarvan nog losse nummers worden gezocht.
    los: i64,
}

pub fn apple_telling(c: &Connection) -> rusqlite::Result<AppleTelling> {
    c.query_row(
        "SELECT (SELECT COUNT(*) FROM releases), COUNT(*) FILTER (WHERE stand = 'gevonden'), \
         COUNT(*) FILTER (WHERE stand = 'controleren'), COUNT(*) FILTER (WHERE stand = 'niets'), \
         (SELECT COUNT(*) FROM tracks), (SELECT COUNT(*) FROM apple_tracks), \
         COUNT(*) FILTER (WHERE los_gezocht = 0 AND stand <> 'controleren') FROM apple_albums",
        [],
        |r| {
            Ok(AppleTelling {
                albums: r.get(0)?,
                gevonden: r.get(1)?,
                controleren: r.get(2)?,
                niets: r.get(3)?,
                nummers: r.get(4)?,
                nummers_gevonden: r.get(5)?,
                los: r.get(6)?,
            })
        },
    )
}

/// Een album om na te kijken.
#[derive(Serialize, utoipa::ToSchema)]
pub struct AppleItem {
    id: i64,
    artist: String,
    title: String,
    medium: String,
    stand: String,
    nummers: i64,
    nummers_gevonden: i64,
}

/// Alles wat niet of niet zeker is gevonden, behalve wat je zelf hebt losgekoppeld.
pub fn apple_nakijken(c: &Connection) -> rusqlite::Result<Vec<AppleItem>> {
    let mut st = c.prepare(
        "SELECT r.id, r.artist, r.title, r.medium, a.stand, \
         (SELECT COUNT(*) FROM tracks t WHERE t.release_id = r.id), \
         (SELECT COUNT(*) FROM tracks t JOIN apple_tracks x ON x.track_id = t.id WHERE t.release_id = r.id) \
         FROM releases r JOIN apple_albums a ON a.release_id = r.id WHERE a.stand <> 'gevonden' AND a.handmatig = 0 \
         ORDER BY a.stand, r.artist COLLATE NOCASE, r.title COLLATE NOCASE",
    )?;
    let v = st.query_map([], |r| {
        Ok(AppleItem {
            id: r.get(0)?,
            artist: r.get(1)?,
            title: r.get(2)?,
            medium: r.get(3)?,
            stand: r.get(4)?,
            nummers: r.get(5)?,
            nummers_gevonden: r.get(6)?,
        })
    })?
    .collect();
    v
}
