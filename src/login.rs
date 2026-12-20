//! Eén wachtwoord voor de hele app, met een sessie per apparaat.
//!
//! `bewaak` weigert alles wat niet uitdrukkelijk open staat; een nieuw adres is dus vanzelf afgeschermd.

use crate::{
    fout::{AppError, Fout, Res},
    AppState,
};
use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{Request, State},
    http::{
        header::{CACHE_CONTROL, COOKIE, SET_COOKIE},
        HeaderMap, HeaderValue, Method, StatusCode,
    },
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use blake2::{Blake2s256, Digest};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fmt::Write,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;
use utoipa::ToSchema;

const DAG: i64 = 24 * 3600;
/// Zo lang blijf je ingelogd na je laatste bezoek.
const GELDIG: i64 = 90 * DAG;
/// Vaker dan dit hoeft het laatste bezoek niet te worden bijgewerkt.
const BIJWERKEN: i64 = 3600;
pub const MIN_TEKENS: usize = 10;
const MAX_TEKENS: usize = 200;
/// Eigen header op elke wijziging. Een andere site kan die niet meesturen zonder toestemming van deze server.
pub const EIGEN_HEADER: &str = "x-platenkast";

/* ---------- pogingen ---------- */

/// Remt raden af. Achter een reverse proxy lijkt elk apparaat op hetzelfde adres, dus de rem geldt voor iedereen samen.
#[derive(Default)]
pub struct Rem {
    mis: u32,
    laatste: Option<Instant>,
}

impl Rem {
    /// Na vijf missers 5, 10, 20, 40 en daarna steeds 60 seconden.
    fn wachttijd(&self) -> Duration {
        match self.mis {
            0..=4 => Duration::ZERO,
            n => Duration::from_secs((5 << (n - 5).min(4)).min(60)),
        }
    }
    fn controleer(&mut self) -> Res<()> {
        let Some(sinds) = self.laatste.map(|t| t.elapsed()) else { return Ok(()) };
        if sinds > Duration::from_secs(15 * 60) {
            *self = Self::default();
        }
        match self.wachttijd().saturating_sub(sinds).as_secs_f32().ceil() as u32 {
            0 => Ok(()),
            s => Err(AppError::new(429, format!("Te veel pogingen. Probeer het over {s} seconden opnieuw"))),
        }
    }
    fn misser(&mut self) {
        self.mis += 1;
        self.laatste = Some(Instant::now());
    }
}

/// Het slot zorgt ook dat er nooit meer dan één (zware) hash tegelijk wordt berekend.
pub type Slot = Mutex<Rem>;

/* ---------- wachtwoord ---------- */

fn keur(wachtwoord: &str) -> Res<()> {
    match wachtwoord.chars().count() {
        n if n < MIN_TEKENS => Err(AppError::new(400, format!("Kies een wachtwoord van minstens {MIN_TEKENS} tekens"))),
        n if n > MAX_TEKENS => Err(AppError::new(400, format!("Het wachtwoord mag hooguit {MAX_TEKENS} tekens lang zijn"))),
        _ => Ok(()),
    }
}

fn maak_hash(wachtwoord: &str) -> Res<String> {
    let h: argon2::password_hash::phc::PasswordHash = Argon2::default().hash_password(wachtwoord.as_bytes())?;
    Ok(h.to_string())
}

fn klopt(wachtwoord: &str, hash: &str) -> Res<bool> {
    let hash = PasswordHash::new(hash)?;
    Ok(Argon2::default().verify_password(wachtwoord.as_bytes(), &hash).is_ok())
}

fn lees_hash(c: &Connection) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT hash FROM login", [], |r| r.get(0)).optional()
}

/// Stelt het wachtwoord in en logt alle apparaten uit.
fn vervang(c: &Connection, hash: &str) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute("INSERT INTO login (id, hash) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET hash = excluded.hash", [hash])?;
    tx.execute("DELETE FROM sessies", [])?;
    tx.commit()
}

/// Voor de opdracht `platenkast wachtwoord`.
pub fn stel_in(c: &Connection, wachtwoord: &str) -> Result<(), String> {
    keur(wachtwoord).and_then(|_| maak_hash(wachtwoord)).and_then(|h| Ok(vervang(c, &h)?)).map_err(|e| e.1)
}

/// Controleert een poging tegen het ingestelde wachtwoord, met de rem erop.
async fn controleer(s: &AppState, rem: &mut Rem, wachtwoord: String) -> Res<()> {
    rem.controleer()?;
    let hash = lees_hash(&s.db.lock().unwrap())?.ok_or_else(|| AppError::new(409, "Er is nog geen wachtwoord ingesteld"))?;
    if wachtwoord.len() <= MAX_TEKENS * 4 && tokio::task::spawn_blocking(move || klopt(&wachtwoord, &hash)).await?? {
        *rem = Rem::default();
        return Ok(());
    }
    rem.misser();
    tracing::warn!("mislukte inlogpoging ({} op rij)", rem.mis);
    Err(AppError::new(403, "Dit wachtwoord klopt niet"))
}

/* ---------- sessies ---------- */

fn nu() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn token_hash(token: &str) -> String {
    hex(&Blake2s256::digest(token.as_bytes()))
}

fn nieuwe_sessie(c: &Connection) -> Res<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b)?;
    let token = hex(&b);
    c.execute("DELETE FROM sessies WHERE gebruikt < ?1", [nu() - GELDIG])?;
    c.execute("INSERT INTO sessies (token, gebruikt) VALUES (?1, ?2)", params![token_hash(&token), nu()])?;
    Ok(token)
}

/// `None`: niet ingelogd. `Some(true)`: de cookie moet worden verlengd.
fn sessie(c: &Connection, token: &str) -> rusqlite::Result<Option<bool>> {
    let hash = token_hash(token);
    let gebruikt: Option<i64> = c
        .query_row("SELECT gebruikt FROM sessies WHERE token = ?1 AND gebruikt >= ?2", params![hash, nu() - GELDIG], |r| r.get(0))
        .optional()?;
    let Some(gebruikt) = gebruikt else { return Ok(None) };
    let verleng = nu() - gebruikt >= BIJWERKEN;
    if verleng {
        c.execute("UPDATE sessies SET gebruikt = ?2 WHERE token = ?1", params![hash, nu()])?;
    }
    Ok(Some(verleng))
}

/// Via HTTPS een aparte, strengere cookie: `__Host-` kan een andere site op hetzelfde domein niet overschrijven.
fn cookie_naam(h: &HeaderMap) -> &'static str {
    let https = h.get("x-forwarded-proto").is_some_and(|p| p.as_bytes().eq_ignore_ascii_case(b"https"));
    if https { "__Host-platenkast" } else { "platenkast" }
}

fn lees_cookie<'a>(h: &'a HeaderMap, naam: &str) -> Option<&'a str> {
    h.get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(n, _)| *n == naam)
        .map(|(_, w)| w)
}

fn zet_cookie(naam: &str, token: &str, duur: i64) -> Res<HeaderValue> {
    let secure = if naam.starts_with("__Host-") { "; Secure" } else { "" };
    Ok(format!("{naam}={token}; Path=/; Max-Age={duur}; HttpOnly; SameSite=Strict{secure}").parse()?)
}

fn met_sessie(s: &AppState, h: &HeaderMap) -> Res<Response> {
    let token = nieuwe_sessie(&s.db.lock().unwrap())?;
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, zet_cookie(cookie_naam(h), &token, GELDIG)?)]).into_response())
}

/* ---------- bewaking ---------- */

fn open(m: &Method, pad: &str) -> bool {
    match pad {
        "/" | "/style.css" | "/thema.js" | "/app.js" | "/api/health" => true,
        "/api/v1/login" => m != Method::DELETE,
        // Alleen het eerste wachtwoord; wijzigen gaat met PUT en vraagt wel een login.
        "/api/v1/wachtwoord" => m == Method::POST,
        _ => pad.starts_with("/fonts/") || pad.starts_with("/logo/"),
    }
}

pub async fn bewaak(State(s): State<AppState>, req: Request, next: Next) -> Res<Response> {
    let pad = req.uri().path();
    if !req.method().is_safe() && !req.headers().contains_key(EIGEN_HEADER) {
        return Err(AppError::new(403, "Dit verzoek kwam niet van Platenkast zelf"));
    }
    let mut verlengd = None;
    if !open(req.method(), pad) {
        let naam = cookie_naam(req.headers());
        let token = lees_cookie(req.headers(), naam).unwrap_or_default();
        match sessie(&s.db.lock().unwrap(), token)? {
            None => return Err(AppError::new(401, "Log eerst in")),
            Some(true) => verlengd = Some(zet_cookie(naam, token, GELDIG)?),
            Some(false) => {}
        }
    }
    // Niets achter de login mag in een tussenliggende cache belanden; hoezen wel in die van de browser zelf.
    let cache = if pad.starts_with("/covers/") { Some("private") } else { pad.starts_with("/api/").then_some("no-store") };
    let mut resp = next.run(req).await;
    if let Some(c) = cache {
        resp.headers_mut().entry(CACHE_CONTROL).or_insert(HeaderValue::from_static(c));
    }
    // Na een nieuw wachtwoord of uitloggen stuurt de app zelf al een cookie; de oude mag die niet vervangen.
    if let Some(c) = verlengd.filter(|_| !resp.headers().contains_key(SET_COOKIE)) {
        resp.headers_mut().append(SET_COOKIE, c);
    }
    Ok(resp)
}

/* ---------- API ---------- */

#[derive(Serialize, ToSchema)]
pub struct Stand {
    /// Er is een wachtwoord gekozen.
    ingesteld: bool,
    ingelogd: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct Inloggen {
    wachtwoord: String,
}

#[derive(Deserialize, ToSchema)]
pub struct Wijzigen {
    huidig: String,
    nieuw: String,
}

/// Is er een wachtwoord, en ben je ingelogd?
#[utoipa::path(get, path = "/api/v1/login", tag = "login", security(()), responses((status = 200, body = Stand, description = "Gelukt")))]
pub async fn api_stand(State(s): State<AppState>, h: HeaderMap) -> Res<Response> {
    let conn = s.db.lock().unwrap();
    let naam = cookie_naam(&h);
    let token = lees_cookie(&h, naam).unwrap_or_default();
    let sessie = sessie(&conn, token)?;
    let mut resp = Json(Stand { ingesteld: lees_hash(&conn)?.is_some(), ingelogd: sessie.is_some() }).into_response();
    if sessie == Some(true) {
        resp.headers_mut().append(SET_COOKIE, zet_cookie(naam, token, GELDIG)?);
    }
    Ok(resp)
}

/// Inloggen; het antwoord zet een cookie.
#[utoipa::path(post, path = "/api/v1/login", tag = "login", security(()), request_body = Inloggen, responses(
    (status = 204, description = "Ingelogd"), (status = 403, body = Fout, description = "Verkeerd wachtwoord"),
    (status = 409, body = Fout, description = "Nog geen wachtwoord ingesteld"), (status = 429, body = Fout, description = "Te veel pogingen")))]
pub async fn api_login(State(s): State<AppState>, h: HeaderMap, Json(p): Json<Inloggen>) -> Res<Response> {
    let mut rem = s.slot.lock().await;
    controleer(&s, &mut rem, p.wachtwoord).await?;
    met_sessie(&s, &h)
}

/// Uitloggen op dit apparaat.
#[utoipa::path(delete, path = "/api/v1/login", tag = "login", responses((status = 204, description = "Uitgelogd")))]
pub async fn api_logout(State(s): State<AppState>, h: HeaderMap) -> Res<Response> {
    let naam = cookie_naam(&h);
    let token = lees_cookie(&h, naam).unwrap_or_default();
    s.db.lock().unwrap().execute("DELETE FROM sessies WHERE token = ?1", [token_hash(token)])?;
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, zet_cookie(naam, "", 0)?)]).into_response())
}

/// Het eerste wachtwoord kiezen; kan maar één keer.
#[utoipa::path(post, path = "/api/v1/wachtwoord", tag = "login", security(()), request_body = Inloggen, responses(
    (status = 204, description = "Ingesteld, en meteen ingelogd"), (status = 400, body = Fout, description = "Te kort of te lang"),
    (status = 409, body = Fout, description = "Er is al een wachtwoord")))]
pub async fn api_instellen(State(s): State<AppState>, h: HeaderMap, Json(p): Json<Inloggen>) -> Res<Response> {
    let _slot = s.slot.lock().await;
    if lees_hash(&s.db.lock().unwrap())?.is_some() {
        return Err(AppError::new(409, "Er is al een wachtwoord ingesteld"));
    }
    keur(&p.wachtwoord)?;
    let hash = tokio::task::spawn_blocking(move || maak_hash(&p.wachtwoord)).await??;
    vervang(&s.db.lock().unwrap(), &hash)?;
    tracing::info!("wachtwoord ingesteld");
    met_sessie(&s, &h)
}

/// Wachtwoord wijzigen; alle andere apparaten worden uitgelogd.
#[utoipa::path(put, path = "/api/v1/wachtwoord", tag = "login", request_body = Wijzigen, responses(
    (status = 204, description = "Gewijzigd"), (status = 400, body = Fout, description = "Te kort of te lang"),
    (status = 403, body = Fout, description = "Het huidige wachtwoord klopt niet"), (status = 429, body = Fout, description = "Te veel pogingen")))]
pub async fn api_wijzigen(State(s): State<AppState>, h: HeaderMap, Json(p): Json<Wijzigen>) -> Res<Response> {
    keur(&p.nieuw)?;
    let mut rem = s.slot.lock().await;
    controleer(&s, &mut rem, p.huidig).await?;
    let hash = tokio::task::spawn_blocking(move || maak_hash(&p.nieuw)).await??;
    vervang(&s.db.lock().unwrap(), &hash)?;
    tracing::info!("wachtwoord gewijzigd");
    met_sessie(&s, &h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rem_loopt_op_tot_een_minuut() {
        let mut r = Rem::default();
        let mut tijden = vec![];
        for _ in 0..12 {
            r.misser();
            tijden.push(r.wachttijd().as_secs());
        }
        assert_eq!(tijden, [0, 0, 0, 0, 5, 10, 20, 40, 60, 60, 60, 60]);
        assert_eq!(r.controleer().err().unwrap().0, 429);
        r.laatste = Instant::now().checked_sub(Duration::from_secs(16 * 60)).or(r.laatste);
        assert!(r.controleer().is_ok());
        assert_eq!(r.mis, 0);
    }

    #[test]
    fn sessie_verloopt_en_wordt_verlengd() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::setup(&c).unwrap();
        let t = nieuwe_sessie(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let zet = |geleden: i64| c.execute("UPDATE sessies SET gebruikt = ?1", [nu() - geleden]).unwrap();
        assert_eq!(sessie(&c, &t).unwrap(), Some(false));
        assert_eq!(sessie(&c, "").unwrap(), None);
        zet(GELDIG - 60);
        assert_eq!(sessie(&c, &t).unwrap(), Some(true));
        assert_eq!(sessie(&c, &t).unwrap(), Some(false), "weer vers");
        zet(GELDIG + 60);
        assert_eq!(sessie(&c, &t).unwrap(), None);
        let opgeslagen: String = c.query_row("SELECT token FROM sessies", [], |r| r.get(0)).unwrap();
        assert_ne!(opgeslagen, t, "het token zelf staat niet in de database");
    }
}
