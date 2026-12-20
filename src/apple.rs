//! Koppeling met Apple Music: zoekt bij elk album en elk nummer het Apple-ID op.
//!
//! Gebruikt de openbare zoekdienst van Apple, zonder account of sleutel. Apple staat ongeveer twintig verzoeken per minuut
//! toe; daarom gaat alles, ook zoeken vanuit de browser, door dezelfde wachtrij. Het afspelen doet de speler van Apple.

use crate::{
    db::{self, AppleAlbum, AppleNummer, Release},
    fout::Fout,
    koppel::{self, Album, Nummer},
    AppError, AppState, Res,
};
use axum::{extract::{Path, Query, State}, Json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{env, sync::Mutex, time::Duration};
use tokio::time::{sleep, sleep_until, Instant};

const API: &str = "https://itunes.apple.com";
const TUSSENPOOS: Duration = Duration::from_millis(3500);
/// Zo vaak kijkt de achtergrondtaak of er nieuwe albums zijn.
const RUST: Duration = Duration::from_secs(5);
/// Wachttijd na een storing; verdubbelt tot het maximum.
const STRAF: Duration = Duration::from_secs(60);
const STRAF_MAX: Duration = Duration::from_secs(30 * 60);

pub struct Apple {
    http: reqwest::Client,
    basis: String,
    /// Landcode van de catalogus; `None` = uitgeschakeld.
    land: Option<String>,
    poos: Duration,
    vorige: tokio::sync::Mutex<Option<Instant>>,
    fout: Mutex<Option<String>>,
}

pub fn geldig_land(l: &str) -> bool {
    l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase())
}

impl Apple {
    pub fn uit_omgeving() -> Self {
        let land = env::var("APPLE_LAND").unwrap_or_default().trim().to_lowercase();
        let land = match land.as_str() {
            "" => Some("nl".to_string()),
            "uit" => None,
            l if geldig_land(l) => Some(land),
            _ => {
                tracing::warn!("APPLE_LAND is geen landcode van twee letters: {land}; de koppeling met Apple Music staat uit");
                None
            }
        };
        match env::var("APPLE_API_URL") {
            Ok(basis) => Self::nieuw(land, basis, Duration::ZERO),
            Err(_) => Self::nieuw(land, API.into(), TUSSENPOOS),
        }
    }

    pub fn nieuw(land: Option<String>, basis: String, poos: Duration) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Platenkast/", env!("CARGO_PKG_VERSION"), " +self-hosted"))
            .timeout(Duration::from_secs(25))
            .build()
            .expect("HTTP-client");
        Self { http, basis, land, poos, vorige: Default::default(), fout: Default::default() }
    }

    fn land(&self) -> Res<&str> {
        self.land.as_deref().ok_or_else(|| AppError::new(503, "De koppeling met Apple Music staat uit op de server"))
    }

    async fn vraag(&self, pad: &str, params: &[(&str, &str)]) -> Res<Vec<Value>> {
        let land = self.land()?;
        {
            let mut vorige = self.vorige.lock().await;
            if let Some(t) = *vorige {
                sleep_until(t + self.poos).await;
            }
            *vorige = Some(Instant::now());
        }
        let weg = |e: reqwest::Error| {
            tracing::warn!("Apple Music: {e:?}");
            AppError::new(503, "Apple Music is niet bereikbaar; probeer het later opnieuw")
        };
        let r = self.http.get(format!("{}/{pad}", self.basis)).query(&[("country", land)]).query(params).send().await.map_err(weg)?;
        match r.status().as_u16() {
            200..=299 => {}
            403 | 429 => return Err(AppError::new(429, "Apple laat even geen zoekopdrachten toe; probeer het over een paar minuten opnieuw")),
            // Deze vraag begrijpt Apple niet; opnieuw proberen helpt dan ook niet.
            c @ 400..=499 => {
                tracing::warn!("Apple Music gaf status {c} op {pad} {params:?}");
                return Ok(vec![]);
            }
            c => return Err(AppError::new(503, format!("Apple Music gaf status {c}; probeer het later opnieuw"))),
        }
        let mut v: Value = r.json().await.map_err(weg)?;
        Ok(match v["results"].take() {
            Value::Array(a) => a,
            _ => vec![],
        })
    }

    /// Albums met hun nummers.
    async fn albums(&self, ids: &[i64]) -> Res<Vec<Album>> {
        let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        Ok(lees(&self.vraag("lookup", &[("id", &ids), ("entity", "song"), ("limit", "200")]).await?))
    }

    async fn zoek_albums(&self, term: &str) -> Res<Vec<Album>> {
        Ok(lees(&self.vraag("search", &[("term", term), ("media", "music"), ("entity", "album"), ("limit", "25")]).await?))
    }

    /// Zoekt het album: eerst op barcode, dan op naam.
    async fn zoek(&self, r: &Release) -> Res<db::Koppeling> {
        let mut beste: Option<(koppel::Oordeel, Album)> = None;
        let mut kies = |lijst: Vec<Album>, barcode: bool| {
            for a in lijst {
                if let Some(o) = koppel::beoordeel(r, &a, barcode) {
                    if beste.as_ref().is_none_or(|(b, _)| (o.zeker, o.punten) > (b.zeker, b.punten)) {
                        beste = Some((o, a));
                    }
                }
            }
            beste.as_ref().is_some_and(|(b, _)| b.zeker)
        };
        let code: String = r.barcode.chars().filter(char::is_ascii_digit).collect();
        let mut klaar = false;
        if (11..=14).contains(&code.len()) {
            klaar = kies(lees(&self.vraag("lookup", &[("upc", &code), ("entity", "song"), ("limit", "200")]).await?), true);
        }
        if !klaar {
            let titel = koppel::kaal(&r.title);
            let term = if koppel::verzamel(&r.artist) { titel.clone() } else { format!("{} {titel}", r.artist) };
            let mut v = self.zoek_albums(&term).await?;
            v.retain(|a| koppel::zelfde_artiest(&r.artist, &a.artiest));
            v.sort_by_key(|a| (koppel::kaal(&a.titel) != titel, (a.aantal - r.tracks.len() as i64).abs()));
            let ids: Vec<i64> = v.iter().take(4).map(|a| a.id).collect();
            if !ids.is_empty() {
                kies(self.albums(&ids).await?, false);
            }
        }
        Ok(match beste {
            Some((o, a)) => maak(r, &a, &o.koppeling, if o.zeker { "gevonden" } else { "controleren" }, false),
            None => db::Koppeling { stand: "niets", ..Default::default() },
        })
    }
}

fn maak(r: &Release, a: &Album, koppeling: &[Option<usize>], stand: &'static str, handmatig: bool) -> db::Koppeling {
    let nummers = r.tracks.iter().zip(koppeling).filter_map(|(t, k)| k.map(|j| (t.id, a.nummers[j].id, a.id))).collect();
    db::Koppeling { stand, album: Some((a.id, a.titel.clone(), a.artiest.clone())), nummers, handmatig }
}

fn tekst(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").trim().to_string()
}

fn nummer(v: &Value) -> Option<Nummer> {
    // Wat alleen te koop is, kan een abonnee niet afspelen.
    if v["kind"] != "song" || v["isStreamable"] == false {
        return None;
    }
    Some(Nummer {
        id: v["trackId"].as_i64()?,
        album_id: v["collectionId"].as_i64()?,
        titel: tekst(v, "trackName"),
        artiest: tekst(v, "artistName"),
        seconden: v["trackTimeMillis"].as_i64().map(|ms| (ms + 500) / 1000),
    })
}

fn lees(v: &[Value]) -> Vec<Album> {
    let nummers: Vec<Nummer> = v.iter().filter_map(nummer).collect();
    v.iter()
        .filter(|a| a["wrapperType"] == "collection")
        .filter_map(|a| {
            let id = a["collectionId"].as_i64()?;
            Some(Album {
                id,
                titel: tekst(a, "collectionName"),
                artiest: tekst(a, "artistName"),
                jaar: tekst(a, "releaseDate").chars().take(4).collect(),
                aantal: a["trackCount"].as_i64().unwrap_or(0),
                nummers: nummers.iter().filter(|n| n.album_id == id).cloned().collect(),
            })
        })
        .collect()
}

/* ---------- achtergrondtaak ---------- */

/// Doet één stuk werk; `false` als er niets te doen is. De voortgang staat in de database, dus een herstart is geen probleem.
/// Is het album tijdens het opzoeken veranderd, dan vervalt de uitkomst en bepaalt de volgende stap wat er nog moet gebeuren.
pub async fn stap(s: &AppState, willekeurig: bool) -> Res<bool> {
    let land = s.apple.land()?;
    let volgende = db::apple_volgende(&s.db.lock().unwrap(), willekeurig)?;
    let Some((r, nieuw)) = volgende else { return Ok(false) };
    if nieuw {
        let k = s.apple.zoek(&r).await?;
        let mut c = s.db.lock().unwrap();
        if db::apple_ongewijzigd(&c, &r)? {
            db::apple_bewaar(&mut c, r.id, land, &k, false)?;
        }
        return Ok(true);
    }
    // Op een livealbum staat vaak geen "live" bij de nummers zelf; los zoeken zou de studioversie opleveren.
    let live = koppel::kaal(&r.title).split(' ').any(|w| w == "live");
    for t in r.tracks.iter().filter(|t| t.apple.is_none() && !live) {
        let artiest = if t.artist.is_empty() { &r.artist } else { &t.artist };
        if koppel::verzamel(artiest) {
            continue;
        }
        let term = format!("{artiest} {}", koppel::kaal(&t.title));
        let v = s.apple.vraag("search", &[("term", &term), ("media", "music"), ("entity", "song"), ("limit", "25")]).await?;
        let v: Vec<Nummer> = v.iter().filter_map(nummer).collect();
        let c = s.db.lock().unwrap();
        if !db::apple_ongewijzigd(&c, &r)? {
            return Ok(true);
        }
        if let Some(j) = koppel::los(t, artiest, &v) {
            db::apple_nummer(&c, t.id, v[j].id, v[j].album_id)?;
        }
    }
    let c = s.db.lock().unwrap();
    if db::apple_ongewijzigd(&c, &r)? {
        db::apple_los_gezocht(&c, r.id)?;
    }
    Ok(true)
}

pub async fn bewaak(s: AppState) {
    if s.apple.land.is_none() {
        tracing::info!("de koppeling met Apple Music staat uit");
        return;
    }
    let mut straf = STRAF;
    let mut mislukt = false;
    loop {
        // Na een fout een willekeurig album: zo houdt één lastig album de rest niet tegen.
        let uitkomst = stap(&s, mislukt).await;
        mislukt = uitkomst.is_err();
        let (fout, wacht) = match uitkomst {
            Ok(meer) => {
                straf = STRAF;
                (None, if meer { Duration::ZERO } else { RUST })
            }
            Err(e) => {
                tracing::warn!("opzoeken bij Apple Music onderbroken, over {} minuten verder: {}", straf.as_secs() / 60, e.1);
                let w = straf;
                straf = (straf * 2).min(STRAF_MAX);
                (Some(if e.0.is_server_error() && e.0 != 503 { "Er ging iets mis op de server; zie het logboek".into() } else { e.1 }), w)
            }
        };
        *s.apple.fout.lock().unwrap() = fout;
        sleep(wacht).await;
    }
}

/* ---------- API ---------- */

#[derive(Serialize, utoipa::ToSchema)]
pub struct AppleOverzicht {
    aan: bool,
    /// Waarom het opzoeken nu stilligt; het gaat vanzelf verder.
    fout: Option<String>,
    #[serde(flatten)]
    telling: db::AppleTelling,
    /// Albums die niet of niet zeker zijn gevonden.
    nakijken: Vec<db::AppleItem>,
}

/// Voortgang van het opzoeken, en de albums om na te kijken.
#[utoipa::path(get, path = "/api/v1/apple", tag = "apple music", responses((status = 200, body = AppleOverzicht, description = "Gelukt")))]
pub async fn apple_overzicht(State(s): State<AppState>) -> Res<Json<AppleOverzicht>> {
    let (telling, nakijken) = {
        let c = s.db.lock().unwrap();
        (db::apple_telling(&c)?, db::apple_nakijken(&c)?)
    };
    let fout = s.apple.fout.lock().unwrap().clone();
    Ok(Json(AppleOverzicht { aan: s.apple.land.is_some(), fout, telling, nakijken }))
}

fn haal(s: &AppState, id: i64) -> Res<Json<Release>> {
    db::get(&s.db.lock().unwrap(), id)?.map(Json).ok_or_else(|| AppError::new(404, "Niet in je collectie"))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AppleZoekQ {
    /// Zoekwoorden of een link naar een album op Apple Music; leeg: artiest en titel van het album.
    #[serde(default)]
    q: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct AppleKandidaat {
    album_id: i64,
    titel: String,
    artiest: String,
    jaar: String,
    aantal: i64,
    url: String,
}

/// Het albumnummer uit een link als `https://music.apple.com/nl/album/naam/123?i=456`.
fn uit_link(q: &str) -> Option<i64> {
    let u = reqwest::Url::parse(q).ok().filter(|u| u.host_str().is_some_and(|h| h == "music.apple.com" || h == "embed.music.apple.com"))?;
    let mut delen = u.path_segments()?.skip_while(|d| *d != "album");
    delen.next()?;
    delen.last()?.parse().ok()
}

/// Albums op Apple Music zoeken om zelf te kiezen.
#[utoipa::path(get, path = "/api/v1/releases/{id}/apple", tag = "apple music", params(("id" = i64, Path), AppleZoekQ), responses((status = 200, body = Vec<AppleKandidaat>, description = "Gelukt"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 429, body = Fout, description = "Limiet van Apple bereikt"), (status = 503, body = Fout, description = "Apple Music staat uit of is niet bereikbaar")))]
pub async fn apple_zoeken(State(s): State<AppState>, Path(id): Path<i64>, Query(p): Query<AppleZoekQ>) -> Res<Json<Vec<AppleKandidaat>>> {
    let Json(r) = haal(&s, id)?;
    let land = s.apple.land()?;
    let q = p.q.trim();
    let v = match uit_link(q) {
        Some(a) => s.apple.albums(&[a]).await?,
        None if q.is_empty() => s.apple.zoek_albums(&format!("{} {}", r.artist, koppel::kaal(&r.title))).await?,
        None => s.apple.zoek_albums(q).await?,
    };
    Ok(Json(v.into_iter().map(|a| AppleKandidaat { url: db::apple_url(land, a.id, None), album_id: a.id, titel: a.titel, artiest: a.artiest, jaar: a.jaar, aantal: a.aantal }).collect()))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct AppleKeuze {
    album_id: i64,
}

/// Zelf het album kiezen, of het voorstel bevestigen.
#[utoipa::path(put, path = "/api/v1/releases/{id}/apple", tag = "apple music", params(("id" = i64, Path)), request_body = AppleKeuze, responses((status = 200, body = Release, description = "Gelukt"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 422, body = Fout, description = "Ongeldige gegevens"), (status = 429, body = Fout, description = "Limiet van Apple bereikt"), (status = 503, body = Fout, description = "Apple Music staat uit of is niet bereikbaar")))]
pub async fn apple_kiezen(State(s): State<AppState>, Path(id): Path<i64>, Json(k): Json<AppleKeuze>) -> Res<Json<Release>> {
    let Json(r) = haal(&s, id)?;
    if r.apple.as_ref().is_some_and(|a| a.stand == "controleren" && a.album_id == Some(k.album_id)) {
        db::apple_bevestig(&s.db.lock().unwrap(), id)?;
        return haal(&s, id);
    }
    let land = s.apple.land()?;
    let v = s.apple.albums(&[k.album_id]).await?;
    let a = v.first().ok_or_else(|| AppError::new(404, "Dit album staat niet op Apple Music in jouw land"))?;
    let k = maak(&r, a, &koppel::koppel(&r.tracks, &a.nummers), "gevonden", true);
    db::apple_bewaar(&mut s.db.lock().unwrap(), id, land, &k, true)?;
    haal(&s, id)
}

/// Opnieuw laten opzoeken; dat gebeurt op de achtergrond.
#[utoipa::path(post, path = "/api/v1/releases/{id}/apple", tag = "apple music", params(("id" = i64, Path)), responses((status = 200, body = Release, description = "Staat in de wachtrij"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 503, body = Fout, description = "Apple Music staat uit")))]
pub async fn apple_opnieuw(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<Release>> {
    s.apple.land()?;
    db::apple_wis(&s.db.lock().unwrap(), id)?;
    haal(&s, id)
}

/// Dit album niet koppelen.
#[utoipa::path(delete, path = "/api/v1/releases/{id}/apple", tag = "apple music", params(("id" = i64, Path)), responses((status = 200, body = Release, description = "Gelukt"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 503, body = Fout, description = "Apple Music staat uit")))]
pub async fn apple_loskoppelen(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<Release>> {
    let land = s.apple.land()?;
    {
        let mut c = s.db.lock().unwrap();
        db::apple_bewaar(&mut c, id, land, &db::Koppeling { stand: "niets", handmatig: true, ..Default::default() }, true)?;
        db::apple_los_gezocht(&c, id)?;
    }
    haal(&s, id)
}

/// Gegevens uit een importbestand: alleen overnemen wat klopt, de rest wordt gewoon opnieuw opgezocht.
pub fn bruikbaar(a: &AppleAlbum) -> bool {
    geldig_land(&a.land)
        && match a.stand.as_str() {
            "gevonden" | "controleren" => a.album_id.is_some_and(|i| i > 0),
            "niets" => a.album_id.is_none(),
            _ => false,
        }
}
pub fn bruikbaar_nummer(n: &AppleNummer) -> bool {
    n.id > 0 && n.album_id > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert_eq!(uit_link("https://music.apple.com/nl/album/naam/123?i=456"), Some(123));
        assert_eq!(uit_link("https://music.apple.com/nl/album/123"), Some(123));
        for q in ["abba gold", "https://evil.com/nl/album/123", "https://music.apple.com/nl/song/x/123", "https://music.apple.com/nl/album/"] {
            assert_eq!(uit_link(q), None, "{q}");
        }
    }
}
