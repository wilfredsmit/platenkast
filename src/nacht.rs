//! Elke nacht automatisch een volledige export (gegevens en hoezen) in `DATA_DIR/backups`.
//!
//! Is er sinds de vorige keer niets gewijzigd, dan komt er geen nieuwe bij: zo blijven de bewaarde
//! back-ups echt verschillende versies. Terugzetten gaat via het gewone importeren.

use crate::{backup, db, fout::Fout, AppError, AppState, Res};
use axum::{
    body::Body,
    extract::{Path, State},
    http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE},
    response::{IntoResponse, Response},
    Json,
};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    collections::hash_map::DefaultHasher,
    env,
    hash::{Hash, Hasher},
    path::{Path as FsPath, PathBuf},
    sync::Mutex,
    time::Duration,
};

/// Vanaf dit uur (lokale tijd) mag de back-up van die dag gemaakt worden.
const UUR: u32 = 3;
const KENMERK: &str = ".laatste";

pub struct Nacht {
    dir: PathBuf,
    /// Aantal te bewaren back-ups; 0 = uitgeschakeld.
    bewaar: usize,
    fout: Mutex<Option<String>>,
}

impl Nacht {
    pub fn uit_omgeving(data: &FsPath) -> Self {
        let dir = env::var("BACKUP_DIR").ok().filter(|d| !d.trim().is_empty()).map_or_else(|| data.join("backups"), PathBuf::from);
        let bewaar = match env::var("BACKUP_KEEP") {
            Ok(v) if !v.trim().is_empty() => v.trim().parse().unwrap_or_else(|_| {
                tracing::warn!("BACKUP_KEEP is geen getal: {v}; er worden er 5 bewaard");
                5
            }),
            _ => 5,
        };
        Self { dir, bewaar, fout: Mutex::new(None) }
    }

    /// Map met back-ups; hier komt ook de kopie van vóór een databasemigratie.
    pub fn dir(&self) -> &FsPath {
        &self.dir
    }
}

/// `platenkast-2026-12-18.zip` geeft `2026-12-18`.
fn datum(name: &str) -> Option<&str> {
    let d = name.strip_prefix("platenkast-")?.strip_suffix(".zip")?;
    let goed = d.len() == 10 && d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    goed.then_some(d)
}

/// Namen van de aanwezige back-ups, de nieuwste eerst.
fn namen(dir: &FsPath) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| datum(n).is_some())
        .collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}

/// Maakt zo nodig een back-up. `nu` is de lokale tijd als "JJJJ-MM-DD UU:MM:SS". Geeft de naam van een nieuwe back-up.
fn maak(conn: &Mutex<Connection>, covers: &FsPath, tmp: &FsPath, dir: &FsPath, bewaar: usize, nu: &str) -> Res<Option<String>> {
    let uur: u32 = nu.get(11..13).and_then(|u| u.parse().ok()).unwrap_or(0);
    let name = format!("platenkast-{}.zip", nu.get(..10).unwrap_or_default());
    if bewaar == 0 || uur < UUR || dir.join(&name).exists() {
        return Ok(None);
    }
    let albums = db::all(&conn.lock().unwrap(), &[])?;
    if albums.is_empty() {
        return Ok(None);
    }
    let mut h = DefaultHasher::new();
    serde_json::to_string(&albums)?.hash(&mut h);
    let kenmerk = format!("{:016x}", h.finish());
    let aanwezig = namen(dir);
    if !aanwezig.is_empty() && std::fs::read_to_string(dir.join(KENMERK)).is_ok_and(|k| k.trim() == kenmerk) {
        return Ok(None);
    }

    std::fs::create_dir_all(dir)?;
    let (mut bron, _) = backup::export(conn, covers, tmp, &[])?;
    // Pas na het volledig wegschrijven krijgt het bestand zijn echte naam.
    let mut doel = tempfile::Builder::new().prefix(".bezig-").tempfile_in(dir)?;
    std::io::copy(&mut bron, &mut doel)?;
    doel.as_file().sync_all()?;
    doel.persist(dir.join(&name))?;
    std::fs::write(dir.join(KENMERK), kenmerk)?;
    for oud in namen(dir).iter().skip(bewaar) {
        std::fs::remove_file(dir.join(oud))?;
    }
    Ok(Some(name))
}

/// Kijkt elk kwartier of er een back-up nodig is; zo wordt een gemiste nacht vanzelf ingehaald.
pub async fn bewaak(s: AppState) {
    if s.nacht.bewaar == 0 {
        tracing::info!("automatische back-up staat uit (BACKUP_KEEP=0)");
        return;
    }
    // Resten van een afgebroken back-up.
    for e in std::fs::read_dir(&s.nacht.dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".bezig-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let mut klok = tokio::time::interval(Duration::from_secs(15 * 60));
    klok.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        klok.tick().await;
        let t = s.clone();
        let uitkomst = tokio::task::spawn_blocking(move || {
            let nu = db::now(&t.db.lock().unwrap())?;
            maak(&t.db, &t.covers, &t.tmp, &t.nacht.dir, t.nacht.bewaar, &nu)
        })
        .await
        .unwrap_or_else(|e| Err(e.into()));
        let fout = match uitkomst {
            Ok(Some(n)) => {
                tracing::info!("back-up gemaakt: {n}");
                None
            }
            Ok(None) => None,
            Err(e) => {
                tracing::error!("automatische back-up mislukt: {}", e.1);
                Some(e.1)
            }
        };
        *s.nacht.fout.lock().unwrap() = fout;
    }
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Bestand {
    naam: String,
    datum: String,
    bytes: u64,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Overzicht {
    aan: bool,
    bewaar: usize,
    fout: Option<String>,
    bestanden: Vec<Bestand>,
}

/// De automatische back-ups.
#[utoipa::path(get, path = "/api/v1/backups", operation_id = "api_backups", tag = "back-up", responses((status = 200, body = Overzicht, description = "Gelukt")))]
pub async fn api_list(State(s): State<AppState>) -> Json<Overzicht> {
    let n = &s.nacht;
    let bestanden = namen(&n.dir)
        .into_iter()
        .filter_map(|naam| {
            let bytes = std::fs::metadata(n.dir.join(&naam)).ok()?.len();
            Some(Bestand { datum: datum(&naam)?.to_string(), bytes, naam })
        })
        .collect();
    let fout = n.fout.lock().unwrap().clone();
    Json(Overzicht { aan: n.bewaar > 0, bewaar: n.bewaar, fout, bestanden })
}

/// Een automatische back-up downloaden. Alleen namen die deze module zelf maakt, dus nooit een ander pad.
#[utoipa::path(get, path = "/api/v1/backups/{name}", tag = "back-up", params(("name" = String, Path)), responses((status = 200, description = "Het zip-bestand", content_type = "application/zip"), (status = 404, body = Fout, description = "Niet gevonden")))]
pub async fn api_download(State(s): State<AppState>, Path(name): Path<String>) -> Res<Response> {
    let weg = || AppError::new(404, "Deze back-up bestaat niet meer");
    datum(&name).ok_or_else(weg)?;
    let file = tokio::fs::File::open(s.nacht.dir.join(&name)).await.map_err(|_| weg())?;
    let len = file.metadata().await?.len();
    Ok((
        [
            (CONTENT_TYPE, "application/zip".to_string()),
            (CONTENT_LENGTH, len.to_string()),
            (CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
            (CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alleen_eigen_namen() {
        assert_eq!(datum("platenkast-2026-12-18.zip"), Some("2026-12-18"));
        for n in ["platenkast-../../../etc.zip", "platenkast-2026-12-18.zip.exe", "platenkast.db", "platenkast-2026/12/18.zip"] {
            assert_eq!(datum(n), None);
        }
    }

    #[test]
    fn maken_overslaan_en_opruimen() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("backups");
        let mut c = Connection::open_in_memory().unwrap();
        db::setup(&c).unwrap();
        let leeg = Mutex::new(Connection::open_in_memory().unwrap());
        db::setup(&leeg.lock().unwrap()).unwrap();
        let id = db::insert(&mut c, &db::NewRelease { discogs_id: 1, title: "Een".into(), medium: "CD".into(), ..Default::default() }).unwrap();
        let c = Mutex::new(c);
        let run = |c: &Mutex<Connection>, bewaar, nu: &str| maak(c, d.path(), d.path(), &dir, bewaar, nu).unwrap_or_else(|e| panic!("{}", e.1));
        let wijzig = |n: &str| db::update(&c.lock().unwrap(), id, None, Some(n)).unwrap();

        assert!(run(&leeg, 2, "2026-01-01 04:00:00").is_none(), "lege collectie");
        assert!(run(&c, 2, "2026-01-01 02:59:00").is_none(), "te vroeg");
        assert!(run(&c, 0, "2026-01-01 04:00:00").is_none(), "uitgeschakeld");
        assert_eq!(run(&c, 2, "2026-01-01 03:00:00").as_deref(), Some("platenkast-2026-01-01.zip"));
        wijzig("a");
        assert!(run(&c, 2, "2026-01-01 05:00:00").is_none(), "één per dag");
        assert!(run(&c, 2, "2026-01-02 03:00:00").is_some());
        assert!(run(&c, 2, "2026-01-03 03:00:00").is_none(), "niets gewijzigd");
        wijzig("b");
        assert!(run(&c, 2, "2026-01-04 03:00:00").is_some());
        assert_eq!(namen(&dir), ["platenkast-2026-01-04.zip", "platenkast-2026-01-02.zip"]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "geen resten");
    }
}
