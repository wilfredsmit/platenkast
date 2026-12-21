//! Artiesten: hun pagina, en twee klussen op de achtergrond.
//!
//! Eerst vult de taak aan welke artiesten op een album staan, voor albums van vóór 0.13.0 en uit oude exports: zo'n album
//! wordt opnieuw opgehaald bij Discogs. Daarna zoekt hij per artiest het artikel op Wikipedia op, en na 90 dagen opnieuw.
//! Tussen twee stappen zit een pauze. Discogs staat 60 verzoeken per minuut toe; zo blijft er ruimte over voor je eigen
//! zoekacties. De voortgang staat in de database, dus een herstart is geen probleem.

use crate::{db, discogs, fout::Fout, wiki::Wikipedia, AppError, AppState, Res};
use axum::{extract::{Path, State}, Json};
use serde::Serialize;
use std::time::Duration;
use tokio::time::sleep;

const TUSSENPOOS: Duration = Duration::from_secs(3);
/// Zo vaak kijkt de achtergrondtaak of er albums bij zijn gekomen, bijvoorbeeld uit een oude export.
const RUST: Duration = Duration::from_secs(5 * 60);
/// Wachttijd na een storing; verdubbelt tot het maximum.
const STRAF: Duration = Duration::from_secs(60);
const STRAF_MAX: Duration = Duration::from_secs(30 * 60);

/// Doet één stuk werk: een album aanvullen of een artiest opzoeken. `false` als er niets te doen is.
pub async fn stap(s: &AppState, willekeurig: bool) -> Res<bool> {
    if s.discogs.heeft_token() && aanvullen(s, willekeurig).await? {
        return Ok(true);
    }
    if !s.wiki.aan() {
        return Ok(false);
    }
    let volgende = db::wiki_volgende(&s.db.lock().unwrap(), willekeurig)?;
    let Some(id) = volgende else { return Ok(false) };
    let w = s.wiki.zoek(id).await?;
    db::wiki_bewaar(&s.db.lock().unwrap(), id, w.as_ref())?;
    Ok(true)
}

/// Vult één album aan met zijn artiesten; `false` als er geen album meer is om aan te vullen.
async fn aanvullen(s: &AppState, willekeurig: bool) -> Res<bool> {
    let volgende = db::artiesten_volgende(&s.db.lock().unwrap(), willekeurig)?;
    let Some((id, discogs_id)) = volgende else { return Ok(false) };
    let artiesten = match s.discogs.release(discogs_id).await {
        Ok(v) => discogs::parse_release(discogs_id, &v).artiesten,
        // Niet meer op Discogs: dan zijn er ook geen artiesten te vinden.
        Err(e) if e.0 == 404 => vec![],
        Err(e) => return Err(e),
    };
    db::artiesten_aangevuld(&mut s.db.lock().unwrap(), id, discogs_id, &artiesten)?;
    Ok(true)
}

pub async fn bewaak(s: AppState) {
    if !s.discogs.heeft_token() {
        tracing::info!("zonder Discogs-token worden de artiesten van bestaande albums niet aangevuld");
    }
    if !s.wiki.aan() {
        tracing::info!("artiestinformatie van Wikipedia staat uit");
    }
    if !s.discogs.heeft_token() && !s.wiki.aan() {
        return;
    }
    let mut straf = STRAF;
    let mut mislukt = false;
    loop {
        // Na een fout een willekeurig album: zo houdt één lastig album de rest niet tegen.
        let uitkomst = stap(&s, mislukt).await;
        mislukt = uitkomst.is_err();
        let wacht = match uitkomst {
            Ok(meer) => {
                straf = STRAF;
                if meer { TUSSENPOOS } else { RUST }
            }
            Err(e) => {
                tracing::warn!("artiesten bijwerken onderbroken, over {} minuten verder: {}", straf.as_secs() / 60, e.1);
                let w = straf;
                straf = (straf * 2).min(STRAF_MAX);
                w
            }
        };
        if wacht == RUST {
            tokio::select! { _ = sleep(wacht) => {}, _ = s.wiki.gewekt() => {} }
        } else {
            sleep(wacht).await;
        }
    }
}

/* ---------- API ---------- */

#[derive(Serialize, utoipa::ToSchema)]
pub struct ArtiestPagina {
    /// Het Discogs-nummer van de artiest.
    pub id: i64,
    pub naam: String,
    /// Het begin van het artikel op Wikipedia; `null` als er geen is, of als het nog niet is opgezocht.
    pub wikipedia: Option<Wikipedia>,
    /// Zijn albums in de collectie, het oudste eerst, zonder tracklist. Kan leeg zijn als ze zijn verwijderd.
    pub albums: Vec<db::Release>,
}

/// Een artiest met zijn albums in de collectie.
#[utoipa::path(get, path = "/api/v1/artiesten/{id}", tag = "collectie", params(("id" = i64, Path, description = "Discogs-nummer van de artiest")), responses((status = 200, body = ArtiestPagina, description = "Gelukt"), (status = 404, body = Fout, description = "Niet gevonden")))]
pub async fn api_artiest(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<ArtiestPagina>> {
    let (a, wikipedia, albums) =
        db::artiest(&s.db.lock().unwrap(), id)?.ok_or_else(|| AppError::new(404, "Deze artiest staat niet in je collectie"))?;
    Ok(Json(ArtiestPagina { id: a.id, naam: a.naam, wikipedia, albums }))
}
