//! Fouten van de API: altijd JSON met `error` (leesbare melding) en `code` (vast kenmerk).
//!
//! Van een interne fout gaat de oorzaak alleen naar het logboek; de browser krijgt een foutnummer om hem terug te vinden.

use axum::{
    body::to_bytes,
    extract::Request,
    http::{
        header::{CONTENT_LENGTH, CONTENT_TYPE},
        StatusCode,
    },
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use utoipa::ToSchema;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Elke fout van de API heeft deze vorm.
#[derive(Serialize, ToSchema)]
pub struct Fout {
    /// Leesbare melding.
    error: String,
    /// Vast kenmerk, bijvoorbeeld `niet_gevonden`.
    #[schema(value_type = String)]
    code: &'static str,
    /// Alleen bij een interne fout: hiermee vind je de oorzaak in het logboek.
    #[serde(skip_serializing_if = "Option::is_none")]
    foutnummer: Option<String>,
}

pub struct AppError(pub StatusCode, pub String);

pub type Res<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: u16, msg: impl Into<String>) -> Self {
        Self(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), msg.into())
    }
}

impl<E: std::fmt::Display> From<E> for AppError {
    fn from(e: E) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
    }
}

fn code(status: StatusCode) -> &'static str {
    match status.as_u16() {
        401 => "niet_ingelogd",
        403 => "geweigerd",
        404 => "niet_gevonden",
        405 => "methode_niet_toegestaan",
        409 => "bestaat_al",
        413 => "te_groot",
        415 => "verkeerd_type",
        429 => "te_veel_verzoeken",
        502 => "discogs_fout",
        503 => "niet_beschikbaar",
        400..=499 => "ongeldig_verzoek",
        _ => "interne_fout",
    }
}

/// Uniek zolang de app draait, en over herstarts heen door de tijd.
fn foutnummer() -> String {
    static TELLER: AtomicU32 = AtomicU32::new(1);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{t:x}-{}", TELLER.fetch_add(1, Ordering::Relaxed))
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let Self(status, melding) = self;
        if status != StatusCode::INTERNAL_SERVER_ERROR {
            return (status, Json(Fout { error: melding, code: code(status), foutnummer: None })).into_response();
        }
        let nummer = foutnummer();
        tracing::error!("interne fout {nummer}: {melding}");
        let error = format!("Er ging iets mis op de server (foutnummer {nummer})");
        (status, Json(Fout { error, code: code(status), foutnummer: Some(nummer) })).into_response()
    }
}

/// Fouten die niet uit de app zelf komen, zoals ongeldige invoer of een onbekend adres, krijgen dezelfde vorm.
pub async fn altijd_json(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let resp = next.run(req).await;
    let status = resp.status();
    let is_json = resp.headers().get(CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"application/json"));
    if !api || is_json || !(status.is_client_error() || status.is_server_error()) {
        return resp;
    }
    let (mut kop, body) = resp.into_parts();
    let uitleg = to_bytes(body, 4096).await.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        return AppError(status, uitleg).into_response();
    }
    let melding = match status.as_u16() {
        404 => "Dit adres bestaat niet",
        405 => "Dat kan niet op dit adres",
        413 => "Het verzoek is te groot",
        415 => "Het verzoek moet JSON bevatten",
        _ => "Ongeldig verzoek",
    };
    let error = if uitleg.is_empty() { melding.to_string() } else { format!("{melding}: {uitleg}") };
    // De overige koppen blijven staan, zoals `Allow` bij een 405.
    let (nieuw, body) = Json(Fout { error, code: code(status), foutnummer: None }).into_response().into_parts();
    kop.headers.remove(CONTENT_LENGTH);
    kop.headers.extend(nieuw.headers);
    Response::from_parts(kop, body)
}
