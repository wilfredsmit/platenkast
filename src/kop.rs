//! Beveiligingskoppen op elk antwoord.
//!
//! HSTS staat hier bewust niet bij: de app is ook zonder HTTPS op het IP-adres te openen. Dat hoort in de reverse proxy.

use axum::{
    extract::Request,
    http::{
        header::{CONTENT_SECURITY_POLICY, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS},
        HeaderName, HeaderValue,
    },
    middleware::Next,
    response::Response,
};

/// Alles van de eigen server; `blob:` is nodig om een barcode uit een gekozen foto te lezen. Alleen de speler van Apple
/// Music mag in een kader op de pagina staan; die kan niet bij de rest van de pagina.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; font-src 'self'; \
                   connect-src 'self'; frame-src https://embed.music.apple.com; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

pub async fn beveiliging(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    for (naam, waarde) in [
        (CONTENT_SECURITY_POLICY, CSP),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (X_FRAME_OPTIONS, "DENY"),
        (REFERRER_POLICY, "same-origin"),
        (HeaderName::from_static("permissions-policy"), "camera=(self), microphone=(), geolocation=()"),
    ] {
        resp.headers_mut().insert(naam, HeaderValue::from_static(waarde));
    }
    resp
}
