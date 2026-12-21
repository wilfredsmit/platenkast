//! Export en import van de collectie als zip: `collectie.json` plus de map `hoezen/`.
//!
//! Importeren gaat in twee stappen: eerst uploaden en controleren (`/api/v1/import`), daarna pas
//! bevestigen (`/api/v1/import/{id}`). Tot de databasetransactie slaagt blijft de collectie ongewijzigd.

use crate::{
    db::{self, Release},
    fout::Fout,
    AppError, AppState, Res, MEDIA,
};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{
        header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE},
        StatusCode,
    },
    response::{IntoResponse, Response},
    Json,
};
use futures_util::StreamExt;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const FORMAT: &str = "platenkast-export";
const VERSION: u32 = 1;
const JSON_NAME: &str = "collectie.json";
const COVER_DIR: &str = "hoezen/";

const MAX_UPLOAD: u64 = 4 << 30; // 4 GiB
const MAX_JSON: u64 = 256 << 20;
const MAX_COVER: u64 = 25 << 20;
/// Zo lang kun je een import nog bevestigen.
const PENDING_TTL: Duration = Duration::from_secs(3600);
/// Zo vaak worden verlopen imports opgeruimd.
const OPRUIMEN: Duration = Duration::from_secs(60);

/// Geüploade, nog niet bevestigde imports. Uit de map halen = tijdelijk bestand weg.
pub type Pending = Arc<Mutex<HashMap<String, (Instant, NamedTempFile)>>>;

#[derive(Serialize)]
struct ManifestOut<'a> {
    formaat: &'a str,
    versie: u32,
    app_versie: &'a str,
    gemaakt_op: &'a str,
    albums: &'a [Release],
}

#[derive(Deserialize)]
struct Header {
    #[serde(default)]
    formaat: String,
    #[serde(default)]
    versie: u32,
}

#[derive(Deserialize)]
struct ManifestIn {
    albums: Vec<Release>,
}

#[derive(Serialize, Default, Debug, PartialEq, utoipa::ToSchema)]
pub struct Preview {
    pub totaal: usize,
    pub nieuw: usize,
    pub bestaand: usize,
    pub hoezen: usize,
    pub hoezen_ontbreken: usize,
    pub per_medium: HashMap<String, usize>,
}

#[derive(Serialize, Default, Debug, PartialEq, utoipa::ToSchema)]
pub struct Outcome {
    pub toegevoegd: usize,
    pub overschreven: usize,
    pub overgeslagen: usize,
    pub hoezen: usize,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::new(400, msg)
}

/* ---------- export ---------- */

pub fn export(db: &Mutex<Connection>, covers: &FsPath, tmp: &FsPath, media: &[String]) -> Res<(File, String)> {
    // De lock alleen vasthouden voor het lezen van de database, niet tijdens het inpakken.
    let (mut albums, now) = {
        let conn = db.lock().unwrap();
        (db::all(&conn, media)?, db::now(&conn)?)
    };
    if albums.is_empty() {
        return Err(AppError::new(404, "Er is niets om te exporteren"));
    }

    // Naamloos tijdelijk bestand: verdwijnt vanzelf, ook als de download wordt afgebroken.
    let mut zip = ZipWriter::new(BufWriter::new(tempfile::tempfile_in(tmp)?));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut done = HashSet::new();
    for a in &mut albums {
        let Some(name) = a.cover.take() else { continue };
        let entry = format!("{COVER_DIR}{name}");
        if done.insert(name.clone()) {
            match File::open(covers.join(&name)) {
                Ok(mut f) => {
                    zip.start_file(entry.as_str(), stored)?;
                    std::io::copy(&mut f, &mut zip)?;
                }
                Err(e) => {
                    tracing::warn!("hoes {name} ontbreekt in de export: {e}");
                    done.remove(&name);
                    continue;
                }
            }
        }
        a.cover = Some(entry);
    }
    zip.start_file(JSON_NAME, deflated)?;
    serde_json::to_writer_pretty(
        &mut zip,
        &ManifestOut {
            formaat: FORMAT,
            versie: VERSION,
            app_versie: env!("CARGO_PKG_VERSION"),
            gemaakt_op: &now,
            albums: &albums,
        },
    )?;
    let mut file = zip.finish()?.into_inner().map_err(|e| e.into_error())?;
    file.flush()?;
    file.seek(SeekFrom::Start(0))?;
    Ok((file, now.chars().take(10).collect()))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExportQ {
    #[serde(default)]
    media: String,
}

/// De collectie als zip downloaden.
#[utoipa::path(get, path = "/api/v1/export", tag = "back-up", params(ExportQ), responses((status = 200, description = "Zip met `collectie.json` en `hoezen/`", content_type = "application/zip"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 404, body = Fout, description = "Niet gevonden")))]
pub async fn api_export(State(s): State<AppState>, Query(q): Query<ExportQ>) -> Res<Response> {
    let media: Vec<String> = q.media.split(',').map(str::trim).filter(|m| !m.is_empty()).map(String::from).collect();
    if let Some(m) = media.iter().find(|m| !MEDIA.contains(&m.as_str())) {
        return Err(bad(format!("Onbekend medium: {m}")));
    }
    let (file, date) = tokio::task::spawn_blocking(move || export(&s.db, &s.covers, &s.tmp, &media)).await??;
    let len = file.metadata()?.len();
    let stream = tokio_util::io::ReaderStream::new(tokio::fs::File::from_std(file));
    Ok((
        [
            (CONTENT_TYPE, "application/zip".to_string()),
            (CONTENT_LENGTH, len.to_string()),
            (CONTENT_DISPOSITION, format!("attachment; filename=\"platenkast-{date}.zip\"")),
            (CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

/* ---------- import ---------- */

struct Archive {
    zip: ZipArchive<BufReader<File>>,
    /// Map binnen de zip; niet leeg als iemand de uitgepakte export opnieuw heeft ingepakt.
    prefix: String,
    albums: Vec<Release>,
}

fn open(path: &FsPath) -> Res<Archive> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))
        .map_err(|_| bad("Dit is geen geldig of een beschadigd zip-bestand"))?;
    let json_name = zip
        .file_names()
        .filter_map(Result::ok) // een onleesbare naam is nooit collectie.json
        .filter(|n| !n.starts_with("__MACOSX/") && (n == JSON_NAME || n.ends_with(&format!("/{JSON_NAME}"))))
        .min_by_key(|n| n.len())
        .map(|n| n.into_owned())
        .ok_or_else(|| bad("Dit is geen Platenkast-export: collectie.json ontbreekt"))?;

    let mut json = Vec::new();
    zip.by_name(&json_name)
        .map_err(|e| bad(format!("collectie.json is niet leesbaar: {e}")))?
        .take(MAX_JSON + 1)
        .read_to_end(&mut json)
        .map_err(|e| bad(format!("collectie.json is beschadigd: {e}")))?;
    if json.len() as u64 > MAX_JSON {
        return Err(bad("collectie.json is te groot"));
    }

    // Eerst alleen de kop, zodat een nieuwere versie een begrijpelijke melding geeft.
    let head: Header = serde_json::from_slice(&json).map_err(|e| bad(format!("collectie.json is ongeldig: {e}")))?;
    if head.formaat != FORMAT {
        return Err(bad("Dit is geen Platenkast-export"));
    }
    if head.versie == 0 || head.versie > VERSION {
        return Err(bad(format!(
            "Exportversie {} wordt niet ondersteund; werk Platenkast eerst bij",
            head.versie
        )));
    }
    let m: ManifestIn = serde_json::from_slice(&json).map_err(|e| bad(format!("collectie.json is ongeldig: {e}")))?;
    for (i, a) in m.albums.iter().enumerate() {
        if a.title.trim().is_empty() {
            return Err(bad(format!("Album {} in de export heeft geen titel", i + 1)));
        }
        if !MEDIA.contains(&a.medium.as_str()) {
            return Err(bad(format!("“{}” heeft een onbekend medium: {}", a.title, a.medium)));
        }
    }
    let prefix = json_name[..json_name.len() - JSON_NAME.len()].to_string();
    Ok(Archive { zip, prefix, albums: m.albums })
}

/// Zelfde album? Op Discogs-nummer, en zonder nummer op de velden die een uitgave bepalen.
fn key(a: &Release) -> String {
    match a.discogs_id {
        Some(id) => id.to_string(),
        None => [&a.artist, &a.title, &a.medium, &a.catno, &a.barcode].map(|s| s.as_str()).join("\u{1f}"),
    }
}

fn preview(conn: &Mutex<Connection>, path: &FsPath) -> Res<Preview> {
    let ar = open(path)?;
    let mut p = Preview { totaal: ar.albums.len(), ..Default::default() };
    let mut seen = HashSet::new();
    let conn = conn.lock().unwrap();
    for a in &ar.albums {
        if !seen.insert(key(a)) || db::find_same(&conn, a)?.is_some() {
            p.bestaand += 1;
        } else {
            p.nieuw += 1;
        }
        *p.per_medium.entry(a.medium.clone()).or_default() += 1;
        if let Some(c) = &a.cover {
            match ar.zip.index_for_name(&format!("{}{c}", ar.prefix)) {
                Some(_) => p.hoezen += 1,
                None => p.hoezen_ontbreken += 1,
            }
        }
    }
    Ok(p)
}

/// Extensie op basis van de inhoud; al het andere (svg, html, ...) weigeren we.
pub fn image_ext(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(b"GIF8") {
        Some("gif")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Weggeschreven hoezen; wat bij het opruimen niet is vrijgegeven, wordt weer verwijderd.
struct NewCovers {
    dir: PathBuf,
    names: HashSet<String>,
}

impl Drop for NewCovers {
    fn drop(&mut self) {
        for n in &self.names {
            let _ = std::fs::remove_file(self.dir.join(n));
        }
    }
}

fn apply(db: &Mutex<Connection>, covers: &FsPath, path: &FsPath, overwrite: bool) -> Res<Outcome> {
    let Archive { mut zip, prefix, albums } = open(path)?;
    let mut out = Outcome::default();

    // Bepaal wat er moet gebeuren, zonder de database bezet te houden tijdens het uitpakken.
    let mut seen = HashSet::new();
    let mut todo = vec![];
    {
        let conn = db.lock().unwrap();
        for a in albums {
            if !seen.insert(key(&a)) || (!overwrite && db::find_same(&conn, &a)?.is_some()) {
                out.overgeslagen += 1;
            } else {
                todo.push(a);
            }
        }
    }

    // Hoezen krijgen altijd een nieuwe, zelfgekozen naam: bestaande bestanden blijven intact en
    // namen uit de zip komen nooit in een pad terecht.
    let mut fresh = NewCovers { dir: covers.to_path_buf(), names: HashSet::new() };
    for a in &mut todo {
        let Some(entry) = a.cover.take() else { continue };
        let mut bytes = Vec::new();
        match zip.by_name(&format!("{prefix}{entry}")) {
            Ok(f) => f
                .take(MAX_COVER + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| bad(format!("De hoes van “{}” is beschadigd: {e}", a.title)))?,
            Err(ZipError::FileNotFound) => continue,
            Err(e) => return Err(bad(format!("De hoes van “{}” is niet leesbaar: {e}", a.title))),
        };
        let Some(ext) = image_ext(&bytes).filter(|_| bytes.len() as u64 <= MAX_COVER) else {
            tracing::warn!("hoes {entry} overgeslagen: geen (geschikte) afbeelding");
            continue;
        };
        let stem = a.discogs_id.map_or_else(|| "album".into(), |id| id.to_string());
        let mut f = tempfile::Builder::new()
            .prefix(&format!("{stem}-"))
            .suffix(&format!(".{ext}"))
            .tempfile_in(covers)?;
        f.write_all(&bytes)?;
        let (_, saved) = f.keep()?;
        let name = saved.file_name().unwrap_or_default().to_string_lossy().into_owned();
        fresh.names.insert(name.clone());
        a.cover = Some(name);
    }

    let mut used = vec![];
    let mut old = vec![];
    {
        let mut conn = db.lock().unwrap();
        let tx = conn.transaction()?;
        for a in &todo {
            match db::find_same(&tx, a)? {
                Some(_) if !overwrite => {
                    out.overgeslagen += 1;
                    continue;
                }
                Some(id) => {
                    old.extend(db::replace(&tx, id, a)?.filter(|_| a.cover.is_some()));
                    out.overschreven += 1;
                }
                None => {
                    db::restore(&tx, a)?;
                    out.toegevoegd += 1;
                }
            }
            used.extend(a.cover.clone());
        }
        tx.commit()?;
    }
    out.hoezen = used.len();
    for n in &used {
        fresh.names.remove(n);
    }
    for n in old {
        let _ = std::fs::remove_file(covers.join(n));
    }
    Ok(out)
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Uploaded {
    id: String,
    #[serde(flatten)]
    preview: Preview,
}

/// Stap 1 van importeren: uploaden en controleren. Er wordt nog niets gewijzigd.
#[utoipa::path(post, path = "/api/v1/import", tag = "back-up", request_body(content_type = "application/zip", description = "Een eerder gemaakte export, maximaal 4 GB"), responses((status = 200, body = Uploaded, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 413, body = Fout, description = "Te groot")))]
pub async fn api_upload(State(s): State<AppState>, body: Body) -> Res<Json<Uploaded>> {
    let tmp = tempfile::Builder::new().prefix("import-").tempfile_in(&s.tmp)?;
    let mut file = tokio::fs::File::from_std(tmp.reopen()?);
    let mut stream = body.into_data_stream();
    let mut size = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| bad(format!("Uploaden afgebroken: {e}")))?;
        size += chunk.len() as u64;
        if size > MAX_UPLOAD {
            return Err(AppError::new(413, "Het bestand is groter dan 4 GB"));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;

    let db = s.db.clone();
    let (tmp, preview) =
        tokio::task::spawn_blocking(move || preview(&db, tmp.path()).map(|p| (tmp, p))).await??;
    let id = tmp.path().file_name().unwrap_or_default().to_string_lossy().into_owned();
    s.pending.lock().unwrap().insert(id.clone(), (Instant::now(), tmp));
    Ok(Json(Uploaded { id, preview }))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ApplyReq {
    #[serde(default)]
    overschrijven: bool,
}

/// Gooit verlopen uploads weg, met het bestand op de schijf.
fn ruim_op(pending: &Pending, ttl: Duration) {
    pending.lock().unwrap().retain(|_, (t, _)| t.elapsed() < ttl);
}

/// Ruimt op de achtergrond op, ook als er nooit meer iets wordt geüpload.
pub async fn bewaak(pending: Pending) {
    loop {
        tokio::time::sleep(OPRUIMEN).await;
        ruim_op(&pending, PENDING_TTL);
    }
}

fn take(pending: &Pending, id: &str, ttl: Duration) -> Res<NamedTempFile> {
    ruim_op(pending, ttl);
    pending
        .lock()
        .unwrap()
        .remove(id)
        .map(|(_, f)| f)
        .ok_or_else(|| AppError::new(404, "Deze import is verlopen; kies het bestand opnieuw"))
}

/// Stap 2 van importeren: een gecontroleerde upload verwerken.
#[utoipa::path(post, path = "/api/v1/import/{id}", tag = "back-up", params(("id" = String, Path)), request_body = ApplyReq, responses((status = 200, body = Outcome, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 404, body = Fout, description = "Niet gevonden")))]
pub async fn api_apply(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ApplyReq>,
) -> Res<Json<Outcome>> {
    let file = take(&s.pending, &id, PENDING_TTL)?;
    let wiki = s.wiki.clone();
    let out =
        tokio::task::spawn_blocking(move || apply(&s.db, &s.covers, file.path(), req.overschrijven)).await??;
    tracing::info!("import klaar: {out:?}");
    wiki.wek();
    Ok(Json(out))
}

/// Een upload weggooien zonder te importeren.
#[utoipa::path(delete, path = "/api/v1/import/{id}", tag = "back-up", params(("id" = String, Path)), responses((status = 204, description = "Weggegooid"), (status = 404, body = Fout, description = "Niet gevonden")))]
pub async fn api_cancel(State(s): State<AppState>, Path(id): Path<String>) -> Res<StatusCode> {
    take(&s.pending, &id, PENDING_TTL)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{NewRelease, Track};

    const JPG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    struct Env {
        dir: tempfile::TempDir,
        db: Mutex<Connection>,
    }

    impl Env {
        fn new() -> Self {
            let c = Connection::open_in_memory().unwrap();
            db::setup(&c).unwrap();
            Self { dir: tempfile::tempdir().unwrap(), db: Mutex::new(c) }
        }
        fn add(&self, id: i64, medium: &str, cover: Option<(&str, &[u8])>) -> i64 {
            if let Some((n, b)) = cover {
                std::fs::write(self.dir.path().join(n), b).unwrap();
            }
            let n = NewRelease {
                discogs_id: id,
                title: format!("Titel “{id}” & é"),
                artist: "Band".into(),
                year: Some(1975),
                medium: medium.into(),
                cover: cover.map(|c| c.0.into()),
                notes: "regel 1\nregel 2".into(),
                artiesten: vec![db::Artiest { id: 11, naam: "Band".into() }],
                tracks: vec![
                    Track { position: "A1".into(), title: "Een".into(), duration: "3:21".into(), artist: "".into(), ..Default::default() },
                    Track { position: "A2".into(), title: "Twee".into(), duration: "".into(), artist: "Gast".into(), ..Default::default() },
                ],
                ..Default::default()
            };
            db::insert(&mut self.db.lock().unwrap(), &n).unwrap()
        }
        fn export(&self, media: &[&str]) -> NamedTempFile {
            let media: Vec<String> = media.iter().map(|m| m.to_string()).collect();
            let (mut f, _) = ok(export(&self.db, self.dir.path(), self.dir.path(), &media));
            let mut t = NamedTempFile::new().unwrap();
            std::io::copy(&mut f, &mut t).unwrap();
            t
        }
        fn apply(&self, f: &NamedTempFile, overwrite: bool) -> Res<Outcome> {
            apply(&self.db, self.dir.path(), f.path(), overwrite)
        }
        fn albums(&self) -> Vec<Release> {
            db::all(&self.db.lock().unwrap(), &[]).unwrap()
        }
        fn files(&self) -> usize {
            std::fs::read_dir(self.dir.path()).unwrap().count()
        }
        fn cover(&self, a: &Release) -> Vec<u8> {
            std::fs::read(self.dir.path().join(a.cover.as_ref().unwrap())).unwrap()
        }
    }

    fn ok<T>(r: Res<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn err<T>(r: Res<T>) -> AppError {
        r.err().expect("had moeten mislukken")
    }
    fn zip_of(files: &[(&str, &[u8])]) -> NamedTempFile {
        let t = NamedTempFile::new().unwrap();
        let mut z = ZipWriter::new(t.reopen().unwrap());
        for (n, b) in files {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap();
        t
    }
    fn strip(mut v: Vec<Release>) -> serde_json::Value {
        for a in &mut v {
            a.id = 0;
            a.cover = None;
        }
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn heen_en_terug() {
        let a = Env::new();
        a.add(1, "CD", Some(("1.jpg", JPG)));
        a.add(2, "LP", Some(("2.png", PNG)));
        a.add(3, "Digital", None);
        a.db.lock().unwrap().execute("UPDATE releases SET added_at = '2001-02-03 04:05:06'", []).unwrap();
        let f = a.export(&[]);

        let b = Env::new();
        let p = ok(preview(&b.db, f.path()));
        assert_eq!((p.totaal, p.nieuw, p.bestaand, p.hoezen, p.hoezen_ontbreken), (3, 3, 0, 2, 0));
        assert!(b.albums().is_empty(), "voorbeeld mag niets opslaan");
        let o = ok(b.apply(&f, false));
        assert_eq!(o, Outcome { toegevoegd: 3, hoezen: 2, ..Default::default() });
        assert_eq!(strip(a.albums()), strip(b.albums()));
        let got = b.albums();
        assert_eq!(b.cover(&got[0]), JPG);
        assert_eq!(b.cover(&got[1]), PNG);
        assert!(got[1].cover.as_ref().unwrap().ends_with(".png"));

        // Nogmaals: alles bestaat al, en er blijven geen losse hoezen achter.
        assert_eq!(ok(b.apply(&f, false)).overgeslagen, 3);
        assert_eq!((b.albums().len(), b.files()), (3, 2));
    }

    #[test]
    fn verlopen_import_verdwijnt_van_de_schijf() {
        let d = tempfile::tempdir().unwrap();
        let pending = Pending::default();
        let zet = |id: &str| {
            let f = NamedTempFile::new_in(d.path()).unwrap();
            pending.lock().unwrap().insert(id.into(), (Instant::now(), f));
        };
        let bestanden = || std::fs::read_dir(d.path()).unwrap().count();
        zet("a");
        zet("b");
        ruim_op(&pending, PENDING_TTL);
        assert_eq!(bestanden(), 2, "nog geldig");
        drop(ok(take(&pending, "a", PENDING_TTL)));
        assert_eq!(bestanden(), 1);
        assert_eq!(err(take(&pending, "b", Duration::ZERO)).0, 404, "verlopen");
        assert_eq!(bestanden(), 0);
    }

    #[test]
    fn filter_op_medium() {
        let a = Env::new();
        a.add(1, "CD", None);
        a.add(2, "LP", None);
        a.add(3, "Digital", None);
        let p = ok(preview(&Env::new().db, a.export(&["LP", "Digital"]).path()));
        assert_eq!((p.totaal, p.per_medium.contains_key("CD")), (2, false));
        assert_eq!(err(export(&a.db, a.dir.path(), a.dir.path(), &["Overig".into()])).0, 404);
    }

    #[test]
    fn overschrijven() {
        let a = Env::new();
        let id = a.add(1, "CD", Some(("1.jpg", JPG)));
        a.add(2, "CD", None);
        let f = a.export(&[]);
        db::update(&a.db.lock().unwrap(), id, Some("LP"), Some("gewijzigd")).unwrap();
        std::fs::write(a.dir.path().join("2.png"), PNG).unwrap();
        a.db.lock().unwrap().execute("UPDATE releases SET cover = '2.png' WHERE discogs_id = 2", []).unwrap();

        ok(a.apply(&f, false));
        assert_eq!(a.albums()[0].notes, "gewijzigd");
        assert_eq!(ok(a.apply(&f, true)).overschreven, 2);
        let v = a.albums();
        assert_eq!((v[0].id, v[0].medium.as_str(), v[0].tracks.len()), (id, "CD", 2));
        assert_eq!(a.cover(&v[0]), JPG);
        assert!(!a.dir.path().join("1.jpg").exists(), "oude hoes opgeruimd");
        // Export zonder hoes wist een bestaande hoes niet.
        assert_eq!(a.cover(&v[1]), PNG);
        assert_eq!(a.files(), 2);
    }

    #[test]
    fn fout_laat_alles_ongewijzigd() {
        let a = Env::new();
        a.add(1, "CD", Some(("1.jpg", JPG)));
        a.add(2, "CD", Some(("2.jpg", JPG)));
        let f = a.export(&[]);
        let b = Env::new();
        b.db.lock().unwrap()
            .execute_batch("CREATE TRIGGER stuk BEFORE INSERT ON releases WHEN NEW.discogs_id = 2 BEGIN SELECT RAISE(ABORT, 'stuk'); END;")
            .unwrap();
        err(b.apply(&f, false));
        assert_eq!((b.albums().len(), b.files()), (0, 0));
    }

    #[test]
    fn vreemde_bestanden() {
        let e = Env::new();
        let mut t = NamedTempFile::new().unwrap();
        t.write_all(b"geen zip").unwrap();
        assert_eq!(err(preview(&e.db, t.path())).0, 400);
        for json in [
            &b"{}"[..],
            b"kapot",
            br#"{"formaat":"platenkast-export","versie":99,"albums":"anders"}"#,
            br#"{"formaat":"platenkast-export","versie":1,"albums":[{"title":"","medium":"CD"}]}"#,
            br#"{"formaat":"platenkast-export","versie":1,"albums":[{"title":"x","medium":"MD"}]}"#,
        ] {
            assert_eq!(err(preview(&e.db, zip_of(&[("collectie.json", json)]).path())).0, 400);
        }
        assert_eq!(err(preview(&e.db, zip_of(&[("x.txt", b"x")]).path())).0, 400);
    }

    #[test]
    fn opnieuw_ingepakt_en_onveilige_hoezen() {
        let e = Env::new();
        let json = br#"{"formaat":"platenkast-export","versie":1,"albums":[
            {"title":"goed","medium":"CD","cover":"hoezen/a.jpg"},
            {"title":"goed","medium":"CD","cover":"hoezen/a.jpg"},
            {"title":"html","medium":"LP","discogs_id":7,"cover":"hoezen/b.jpg"},
            {"title":"pad","medium":"LP","discogs_id":8,"cover":"../../../weg.jpg"},
            {"title":"mist","medium":"LP","discogs_id":9,"cover":"hoezen/c.jpg"}]}"#;
        let f = zip_of(&[
            ("__MACOSX/export/collectie.json", b"rommel"),
            ("export/collectie.json", json),
            ("export/hoezen/a.jpg", JPG),
            ("export/hoezen/b.jpg", b"<script>alert(1)</script>"),
            ("export/../../../weg.jpg", JPG),
        ]);
        let p = ok(preview(&e.db, f.path()));
        assert_eq!((p.totaal, p.nieuw, p.bestaand, p.hoezen_ontbreken), (5, 4, 1, 1));
        let o = ok(e.apply(&f, false));
        assert_eq!((o.toegevoegd, o.overgeslagen, o.hoezen), (4, 1, 2));
        assert!(e.albums().iter().all(|a| !a.added_at.is_empty()));
        assert_eq!(e.files(), 2, "alle hoezen staan in de hoezenmap zelf");
        // Ook zonder Discogs-nummer wordt een album herkend.
        assert_eq!(ok(e.apply(&f, false)).overgeslagen, 5);
    }

    #[test]
    fn artiesten_gaan_mee() {
        let a = Env::new();
        a.add(1, "CD", None);
        let f = a.export(&[]);
        let b = Env::new();
        ok(b.apply(&f, false));
        assert_eq!(b.albums()[0].artiesten, [db::Artiest { id: 11, naam: "Band".into() }]);

        // Een export van voor 0.13, of met onbruikbare artiesten: wat er al bekend was, blijft staan.
        for artiesten in ["", r#","artiesten":[{"id":-1,"naam":"x"},{"id":5,"naam":" "},{"naam":"Geen nummer"}]"#] {
            let json = format!(r#"{{"formaat":"platenkast-export","versie":1,"albums":[{{"title":"x","medium":"CD","discogs_id":1{artiesten}}}]}}"#);
            ok(b.apply(&zip_of(&[("collectie.json", json.as_bytes())]), true));
            assert_eq!(b.albums()[0].artiesten.len(), 1);
        }
        // Een nieuwere naam van dezelfde artiest wordt overgenomen, bij al zijn albums.
        let json = br#"{"formaat":"platenkast-export","versie":1,"albums":[{"title":"y","medium":"LP","discogs_id":2,"artiesten":[{"id":11,"naam":"Band Nieuw"},{"id":12,"naam":"Gast"}]}]}"#;
        ok(b.apply(&zip_of(&[("collectie.json", json)]), false));
        let v = b.albums();
        assert_eq!((v[0].artiesten[0].naam.as_str(), v[1].artiesten.len()), ("Band Nieuw", 2));
    }

    #[test]
    fn apple_gaat_mee() {
        let a = Env::new();
        let id = a.add(1, "CD", None);
        a.db.lock().unwrap().execute_batch(&format!(
            "INSERT INTO apple_albums (release_id, stand, album_id, land, handmatig, los_gezocht) VALUES ({id}, 'gevonden', 10, 'nl', 1, 1); \
             INSERT INTO apple_tracks SELECT id, 101, 10 FROM tracks WHERE title = 'Een';")).unwrap();
        let f = a.export(&[]);
        let b = Env::new();
        ok(b.apply(&f, false));
        assert_eq!(strip(a.albums()), strip(b.albums()));
        assert_eq!(b.albums()[0].tracks[0].apple.as_ref().unwrap().url, "https://music.apple.com/nl/album/10?i=101");

        // Een export van voor 0.12 of met onzin erin: dan wordt er gewoon opnieuw gezocht, en een link uit het bestand telt nooit.
        for apple in ["", r#","apple":{"stand":"gevonden","album_id":5,"land":"../x","url":"javascript:alert(1)"}"#] {
            let json = format!(r#"{{"formaat":"platenkast-export","versie":1,"albums":[{{"title":"x","medium":"CD","discogs_id":1,"tracks":[{{"title":"Een","apple":{{"id":1,"album_id":-1,"url":"javascript:alert(1)"}}}}]{apple}}}]}}"#);
            ok(b.apply(&zip_of(&[("collectie.json", json.as_bytes())]), true));
            let v = b.albums();
            assert!(v[0].apple.is_none() && v[0].tracks[0].apple.is_none());
        }
    }
}
