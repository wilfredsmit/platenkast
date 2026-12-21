mod apple;
mod artiest;
mod backup;
mod db;
mod discogs;
mod fout;
mod gezondheid;
mod kop;
mod koppel;
mod login;
mod migratie;
mod nacht;
mod opdracht;
mod wiki;
mod zoek;
#[cfg(test)]
mod api_tests;

use axum::{
    extract::{Path, Query, State},
    http::{header::{CACHE_CONTROL, CONTENT_TYPE}, StatusCode},
    middleware,
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use fout::{AppError, Fout, Res};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    env,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tower_http::{services::ServeDir, trace::TraceLayer};
use utoipa::{openapi, OpenApi};
use utoipa_axum::{router::OpenApiRouter, routes};

const MEDIA: [&str; 4] = ["CD", "LP", "Digital", "Overig"];

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
    discogs: Arc<discogs::Discogs>,
    apple: Arc<apple::Apple>,
    wiki: Arc<wiki::Wiki>,
    covers: PathBuf,
    tmp: PathBuf,
    pending: backup::Pending,
    nacht: Arc<nacht::Nacht>,
    slot: Arc<login::Slot>,
    /// Naam bovenaan de pagina, uit `APP_NAME`.
    naam: Arc<str>,
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct ListQ {
    #[serde(default)]
    q: String,
    #[serde(default)]
    medium: String,
    /// `titel`, `nieuw`, `jaar` of `jaar-af`; anders op artiest.
    #[serde(default)]
    sort: String,
    /// 1 tot en met 200, standaard 48.
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Serialize, utoipa::ToSchema)]
struct Lijst {
    items: Vec<db::Release>,
    /// Aantal gevonden albums, ook buiten deze pagina.
    total: i64,
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct SearchQ {
    #[serde(default)]
    barcode: String,
    #[serde(default)]
    catno: String,
    #[serde(default)]
    q: String,
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct ImgQ {
    url: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
struct AddReq {
    discogs_id: i64,
    medium: Option<String>,
    barcode: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
struct PatchReq {
    medium: Option<String>,
    notes: Option<String>,
}

/// Zoeken en bladeren in de collectie.
#[utoipa::path(get, path = "/api/v1/releases", tag = "collectie", params(ListQ), responses((status = 200, body = Lijst, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer")))]
async fn api_list(State(s): State<AppState>, Query(p): Query<ListQ>) -> Res<Json<Lijst>> {
    let conn = s.db.lock().unwrap();
    let (items, total) = db::list(
        &conn,
        p.q.trim(),
        &p.medium,
        &p.sort,
        p.limit.unwrap_or(48).clamp(1, 200),
        p.offset.unwrap_or(0).max(0),
    )?;
    Ok(Json(Lijst { items, total }))
}

/// Een willekeurig album.
#[utoipa::path(get, path = "/api/v1/random", tag = "collectie", responses((status = 200, body = Option<db::Release>, description = "Een willekeurig album, of `null` bij een lege collectie")))]
async fn api_random(State(s): State<AppState>) -> Res<Json<Option<db::Release>>> {
    let conn = s.db.lock().unwrap();
    Ok(Json(db::random(&conn)?))
}

/// Eén album met tracklist.
#[utoipa::path(get, path = "/api/v1/releases/{id}", tag = "collectie", params(("id" = i64, Path)), responses((status = 200, body = db::Release, description = "Gelukt"), (status = 404, body = Fout, description = "Niet gevonden")))]
async fn api_get(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<db::Release>> {
    let conn = s.db.lock().unwrap();
    db::get(&conn, id)?.map(Json).ok_or_else(|| AppError::new(404, "Niet in je collectie"))
}

#[derive(Serialize, utoipa::ToSchema)]
struct Added {
    #[serde(flatten)]
    release: db::Release,
    /// Discogs heeft wel een hoes, maar die kon niet worden opgehaald.
    hoes_mislukt: bool,
}

/// Haalt de hoes op en bewaart hem onder een nieuwe naam, zodat geen browser de vorige uit de cache toont.
/// `None`: Discogs heeft geen hoes bij deze uitgave.
async fn save_cover(s: &AppState, discogs_id: i64, v: &serde_json::Value) -> Res<Option<String>> {
    let Some(url) = discogs::cover_url(v) else { return Ok(None) };
    let (bytes, _) = s.discogs.image(&url).await?;
    let ext = backup::image_ext(&bytes).ok_or_else(|| AppError::new(502, "Discogs stuurde geen bruikbare afbeelding"))?;
    let t = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let name = format!("{discogs_id}-{t}.{ext}");
    tokio::fs::write(s.covers.join(&name), bytes).await?;
    Ok(Some(name))
}

/// Een uitgave van Discogs toevoegen.
#[utoipa::path(post, path = "/api/v1/releases", tag = "collectie", request_body = AddReq, responses((status = 201, body = Added, description = "Toegevoegd"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 409, body = Fout, description = "Bestaat al"), (status = 422, body = Fout, description = "Ongeldige gegevens"), (status = 429, body = Fout, description = "Limiet van Discogs bereikt"), (status = 502, body = Fout, description = "Discogs gaf een fout"), (status = 503, body = Fout, description = "Geen Discogs-token ingesteld")))]
async fn api_add(State(s): State<AppState>, Json(req): Json<AddReq>) -> Res<(StatusCode, Json<Added>)> {
    {
        let conn = s.db.lock().unwrap();
        if db::find_by_discogs(&conn, req.discogs_id)?.is_some() {
            return Err(AppError::new(409, "Deze uitgave staat al in je collectie"));
        }
    }
    let v = s.discogs.release(req.discogs_id).await?;
    let mut new = discogs::parse_release(req.discogs_id, &v);
    if let Some(m) = req.medium.filter(|m| MEDIA.contains(&m.as_str())) {
        new.medium = m;
    }
    if new.barcode.is_empty() {
        new.barcode = req.barcode.unwrap_or_default().trim().to_string();
    }
    new.notes = req.notes.unwrap_or_default();

    let mut hoes_mislukt = false;
    match save_cover(&s, req.discogs_id, &v).await {
        Ok(name) => new.cover = name,
        Err(e) => {
            hoes_mislukt = true;
            tracing::warn!("hoes van {} niet opgehaald: {}", req.discogs_id, e.1);
        }
    }

    let saved = {
        let mut conn = s.db.lock().unwrap();
        db::insert(&mut conn, &new).and_then(|id| db::get(&conn, id))
    };
    match saved {
        Ok(Some(release)) => {
            s.wiki.wek();
            Ok((StatusCode::CREATED, Json(Added { release, hoes_mislukt })))
        }
        other => {
            if let Some(name) = &new.cover {
                let _ = tokio::fs::remove_file(s.covers.join(name)).await;
            }
            Err(other.err().map_or_else(|| AppError::new(500, "Opslaan mislukt"), AppError::from))
        }
    }
}

/// De hoes (opnieuw) ophalen bij Discogs.
#[utoipa::path(post, path = "/api/v1/releases/{id}/cover", tag = "collectie", params(("id" = i64, Path)), responses((status = 200, body = db::Release, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 429, body = Fout, description = "Limiet van Discogs bereikt"), (status = 502, body = Fout, description = "Discogs gaf een fout"), (status = 503, body = Fout, description = "Geen Discogs-token ingesteld")))]
async fn api_cover(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<db::Release>> {
    let vorige = {
        let conn = s.db.lock().unwrap();
        db::get(&conn, id)?.ok_or_else(|| AppError::new(404, "Niet in je collectie"))?
    };
    let did = vorige.discogs_id.ok_or_else(|| AppError::new(400, "Dit album heeft geen Discogs-nummer"))?;
    let v = s.discogs.release(did).await?;
    let name = save_cover(&s, did, &v).await?.ok_or_else(|| AppError::new(404, "Discogs heeft geen hoes bij deze uitgave"))?;
    let nieuw = {
        let conn = s.db.lock().unwrap();
        db::set_cover(&conn, id, &name).and_then(|_| db::get(&conn, id))
    };
    match nieuw {
        Ok(Some(r)) => {
            if let Some(oud) = vorige.cover {
                let _ = tokio::fs::remove_file(s.covers.join(oud)).await;
            }
            Ok(Json(r))
        }
        ander => {
            let _ = tokio::fs::remove_file(s.covers.join(name)).await;
            Err(ander.err().map_or_else(|| AppError::new(404, "Niet in je collectie"), AppError::from))
        }
    }
}

/// Medium of notities wijzigen; weggelaten velden blijven gelijk.
#[utoipa::path(patch, path = "/api/v1/releases/{id}", tag = "collectie", params(("id" = i64, Path)), request_body = PatchReq, responses((status = 200, body = db::Release, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 422, body = Fout, description = "Ongeldige gegevens")))]
async fn api_patch(State(s): State<AppState>, Path(id): Path<i64>, Json(p): Json<PatchReq>) -> Res<Json<db::Release>> {
    if let Some(m) = &p.medium {
        if !MEDIA.contains(&m.as_str()) {
            return Err(AppError::new(400, "Onbekend medium"));
        }
    }
    let conn = s.db.lock().unwrap();
    if db::update(&conn, id, p.medium.as_deref(), p.notes.as_deref())? == 0 {
        return Err(AppError::new(404, "Niet in je collectie"));
    }
    db::get(&conn, id)?.map(Json).ok_or_else(|| AppError::new(404, "Niet in je collectie"))
}

/// Een album verwijderen.
#[utoipa::path(delete, path = "/api/v1/releases/{id}", tag = "collectie", params(("id" = i64, Path)), responses((status = 204, description = "Verwijderd"), (status = 404, body = Fout, description = "Niet gevonden")))]
async fn api_delete(State(s): State<AppState>, Path(id): Path<i64>) -> Res<StatusCode> {
    let cover = {
        let conn = s.db.lock().unwrap();
        db::delete(&conn, id)?
    };
    match cover {
        None => Err(AppError::new(404, "Niet in je collectie")),
        Some(c) => {
            if let Some(name) = c {
                let _ = tokio::fs::remove_file(s.covers.join(name)).await;
            }
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

/// Zoeken op Discogs; geef minstens één van de drie velden op.
#[utoipa::path(get, path = "/api/v1/discogs/search", tag = "discogs", params(SearchQ), responses((status = 200, body = Vec<discogs::Hit>, description = "Gelukt"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 429, body = Fout, description = "Limiet van Discogs bereikt"), (status = 502, body = Fout, description = "Discogs gaf een fout"), (status = 503, body = Fout, description = "Geen Discogs-token ingesteld")))]
async fn api_search(State(s): State<AppState>, Query(p): Query<SearchQ>) -> Res<Json<Vec<discogs::Hit>>> {
    let mut hits = s.discogs.search(&p.barcode, &p.catno, &p.q).await?;
    let keys: Vec<_> = hits.iter().map(|h| (h.id, discogs::clean_hit(&h.title))).collect();
    let kast = db::in_kast(&s.db.lock().unwrap(), &keys)?;
    for (h, k) in hits.iter_mut().zip(kast) {
        h.in_kast = k;
    }
    Ok(Json(hits))
}

/// Een afbeelding van discogs.com doorgeven.
#[utoipa::path(get, path = "/api/v1/discogs/img", tag = "discogs", params(ImgQ), responses((status = 200, description = "De afbeelding", content_type = "image/*"), (status = 400, body = Fout, description = "Ongeldige invoer"), (status = 404, body = Fout, description = "Niet gevonden"), (status = 502, body = Fout, description = "Discogs gaf een fout"), (status = 503, body = Fout, description = "Geen Discogs-token ingesteld")))]
async fn api_img(State(s): State<AppState>, Query(p): Query<ImgQ>) -> Res<Response> {
    let (bytes, ct) = s.discogs.image(&p.url).await?;
    Ok(([(CONTENT_TYPE, ct), (CACHE_CONTROL, "private, max-age=86400".to_string())], bytes).into_response())
}

/// De pagina met het versienummer uit Cargo.toml: in de voettekst en in de adressen van style.css, thema.js en app.js.
/// Door dat laatste haalt een browser of proxy met een cache na een update altijd de nieuwe bestanden op.
fn index_html(naam: &str) -> String {
    let naam = naam.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    include_str!("../static/index.html").replace("{{VERSIE}}", env!("CARGO_PKG_VERSION")).replace("{{NAAM}}", &naam)
}

const NO_CACHE: (axum::http::HeaderName, &str) = (CACHE_CONTROL, "no-cache");

async fn index(State(s): State<AppState>) -> impl IntoResponse {
    ([NO_CACHE], Html(index_html(&s.naam)))
}
async fn css() -> impl IntoResponse {
    ([(CONTENT_TYPE, "text/css; charset=utf-8"), NO_CACHE], include_str!("../static/style.css"))
}
async fn thema() -> impl IntoResponse {
    ([(CONTENT_TYPE, "text/javascript; charset=utf-8"), NO_CACHE], include_str!("../static/thema.js"))
}
async fn js() -> impl IntoResponse {
    ([(CONTENT_TYPE, "text/javascript; charset=utf-8"), NO_CACHE], include_str!("../static/app.js"))
}
async fn zxing() -> impl IntoResponse {
    (
        [(CONTENT_TYPE, "text/javascript; charset=utf-8"), (CACHE_CONTROL, "public, max-age=604800")],
        include_bytes!("../static/zxing.min.js").as_slice(),
    )
}

async fn font(Path(name): Path<String>) -> Response {
    let bytes: &'static [u8] = match name.as_str() {
        "familjen-grotesk-latin.woff2" => include_bytes!("../static/fonts/familjen-grotesk-latin.woff2"),
        "familjen-grotesk-latin-ext.woff2" => include_bytes!("../static/fonts/familjen-grotesk-latin-ext.woff2"),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(CONTENT_TYPE, "font/woff2"), (CACHE_CONTROL, "public, max-age=604800")], bytes).into_response()
}

async fn logo(Path(name): Path<String>) -> Response {
    let (soort, bytes): (&str, &'static [u8]) = match name.as_str() {
        "logo.webp" => ("image/webp", include_bytes!("../static/logo/logo.webp")),
        "tabblad.png" => ("image/png", include_bytes!("../static/logo/tabblad.png")),
        "beginscherm.png" => ("image/png", include_bytes!("../static/logo/beginscherm.png")),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(CONTENT_TYPE, soort), (CACHE_CONTROL, "public, max-age=604800")], bytes).into_response()
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Platenkast", license(name = "GPL-3.0", identifier = "GPL-3.0-only"),
        description = "Elke wijziging (alles behalve GET) vereist de header `X-Platenkast: 1`. Zonder login antwoordt de API met 401."),
    modifiers(&Beveiligd), security(("sessie" = [])))]
struct Beschrijving;

struct Beveiligd;
impl utoipa::Modify for Beveiligd {
    fn modify(&self, api: &mut openapi::OpenApi) {
        use openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
        let cookie = ApiKeyValue::with_description("platenkast", "Via HTTPS heet de cookie `__Host-platenkast`.");
        let delen = api.components.get_or_insert_default();
        delen.add_security_scheme("sessie", SecurityScheme::ApiKey(ApiKey::Cookie(cookie)));
    }
}

/// Alle API-adressen; de beschrijving volgt uit dezelfde lijst en kan dus niet achterlopen.
fn api() -> (Router<AppState>, openapi::OpenApi) {
    OpenApiRouter::with_openapi(Beschrijving::openapi())
        .routes(routes!(gezondheid::api_health))
        .routes(routes!(login::api_stand, login::api_login, login::api_logout))
        .routes(routes!(login::api_instellen, login::api_wijzigen))
        .routes(routes!(api_list, api_add))
        .routes(routes!(api_get, api_patch, api_delete))
        .routes(routes!(api_cover))
        .routes(routes!(api_random))
        .routes(routes!(artiest::api_artiest))
        .routes(routes!(api_search))
        .routes(routes!(api_img))
        .routes(routes!(apple::apple_overzicht))
        .routes(routes!(apple::apple_zoeken, apple::apple_kiezen, apple::apple_opnieuw, apple::apple_loskoppelen))
        .routes(routes!(backup::api_export))
        .routes(routes!(nacht::api_list))
        .routes(routes!(nacht::api_download))
        .routes(routes!(backup::api_upload))
        .routes(routes!(backup::api_apply, backup::api_cancel))
        .split_for_parts()
}

fn router(state: AppState) -> Router {
    let (api, beschrijving) = api();
    api.route("/api/v1/openapi.json", get(|| async { Json(beschrijving) }))
        .route("/", get(index))
        .route("/style.css", get(css))
        .route("/thema.js", get(thema))
        .route("/app.js", get(js))
        .route("/zxing.min.js", get(zxing))
        .route("/fonts/{name}", get(font))
        .route("/logo/{name}", get(logo))
        .nest_service("/covers", ServeDir::new(&state.covers))
        .layer(middleware::from_fn_with_state(state.clone(), login::bewaak))
        .layer(middleware::from_fn(fout::altijd_json))
        .layer(middleware::from_fn(kop::beveiliging))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

fn data_dir() -> PathBuf {
    PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".into()))
}

/// Zet de mappen en de database klaar en start de server; een fout hier betekent dat de app niet kan draaien.
async fn start() -> Result<(), String> {
    let data = data_dir();
    let map = |p: &PathBuf| std::fs::create_dir_all(p).map_err(|e| format!("map {} aanmaken mislukt: {e}", p.display()));
    let covers = data.join("covers");
    map(&covers)?;
    // Tijdelijke export- en importbestanden; resten van een vorige keer opruimen.
    let tmp = data.join("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    map(&tmp)?;
    let nacht = nacht::Nacht::uit_omgeving(&data);
    let conn = db::init(&data.join("platenkast.db"), nacht.dir())?;

    let token = env::var("DISCOGS_TOKEN").ok().filter(|t| !t.trim().is_empty());
    if token.is_none() {
        tracing::warn!("DISCOGS_TOKEN ontbreekt: zoeken en toevoegen via Discogs werkt pas als die is ingesteld");
    }

    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        discogs: Arc::new(discogs::Discogs::new(token)),
        apple: Arc::new(apple::Apple::uit_omgeving()),
        wiki: Arc::new(wiki::Wiki::uit_omgeving()),
        covers,
        tmp,
        pending: Default::default(),
        nacht: Arc::new(nacht),
        slot: Default::default(),
        naam: env::var("APP_NAME").ok().filter(|n| !n.trim().is_empty()).map_or("Platenkast".into(), |n| n.trim().into()),
    };
    tokio::spawn(nacht::bewaak(state.clone()));
    tokio::spawn(apple::bewaak(state.clone()));
    tokio::spawn(artiest::bewaak(state.clone()));
    tokio::spawn(backup::bewaak(state.pending.clone()));

    let bind = env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&bind).await.map_err(|e| format!("luisteren op {bind} mislukt: {e}"))?;
    tracing::info!("Platenkast {} luistert op http://{bind}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, router(state)).await.map_err(|e| format!("de webserver is gestopt: {e}"))
}

#[tokio::main]
async fn main() -> ExitCode {
    if let Some(opdracht) = env::args().nth(1) {
        let uitkomst = match opdracht.as_str() {
            "wachtwoord" => opdracht::wachtwoord(&data_dir()),
            _ => Err(format!("onbekende opdracht: {opdracht}. Bekend is: wachtwoord")),
        };
        return match uitkomst {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match start().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("Platenkast kan niet draaien: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn versie_staat_op_de_pagina() {
        let html = super::index_html("Jan <b> & Co");
        assert!(html.contains(concat!("Platenkast versie ", env!("CARGO_PKG_VERSION"))));
        assert!(html.contains(concat!("/style.css?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains(concat!("/thema.js?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains(concat!("/app.js?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains("<title>Jan &lt;b&gt; &amp; Co</title>"));
        assert!(!html.contains("{{"));
    }
}
