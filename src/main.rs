mod backup;
mod db;
mod discogs;
mod fout;
mod gezondheid;
mod kop;
mod migratie;
mod nacht;
mod zoek;
#[cfg(test)]
mod api_tests;

use axum::{
    extract::{Path, Query, State},
    http::{header::{CACHE_CONTROL, CONTENT_TYPE}, StatusCode},
    middleware,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fout::{AppError, Res};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    env,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tower_http::{services::ServeDir, trace::TraceLayer};

const MEDIA: [&str; 4] = ["CD", "LP", "Digital", "Overig"];

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
    discogs: Arc<discogs::Discogs>,
    covers: PathBuf,
    tmp: PathBuf,
    pending: backup::Pending,
    nacht: Arc<nacht::Nacht>,
}

#[derive(Deserialize)]
struct ListQ {
    #[serde(default)]
    q: String,
    #[serde(default)]
    medium: String,
    #[serde(default)]
    sort: String,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
struct SearchQ {
    #[serde(default)]
    barcode: String,
    #[serde(default)]
    catno: String,
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
struct ImgQ {
    url: String,
}

#[derive(Deserialize)]
struct AddReq {
    discogs_id: i64,
    medium: Option<String>,
    barcode: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct PatchReq {
    medium: Option<String>,
    notes: Option<String>,
}

async fn api_list(State(s): State<AppState>, Query(p): Query<ListQ>) -> Res<Json<serde_json::Value>> {
    let conn = s.db.lock().unwrap();
    let (items, total) = db::list(
        &conn,
        p.q.trim(),
        &p.medium,
        &p.sort,
        p.limit.unwrap_or(48).clamp(1, 200),
        p.offset.unwrap_or(0).max(0),
    )?;
    Ok(Json(json!({ "items": items, "total": total })))
}

async fn api_random(State(s): State<AppState>) -> Res<Json<Option<db::Release>>> {
    let conn = s.db.lock().unwrap();
    Ok(Json(db::random(&conn)?))
}

async fn api_get(State(s): State<AppState>, Path(id): Path<i64>) -> Res<Json<db::Release>> {
    let conn = s.db.lock().unwrap();
    db::get(&conn, id)?.map(Json).ok_or_else(|| AppError::new(404, "Niet in je collectie"))
}

#[derive(Serialize)]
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
        Ok(Some(release)) => Ok((StatusCode::CREATED, Json(Added { release, hoes_mislukt }))),
        other => {
            if let Some(name) = &new.cover {
                let _ = tokio::fs::remove_file(s.covers.join(name)).await;
            }
            Err(other.err().map_or_else(|| AppError::new(500, "Opslaan mislukt"), AppError::from))
        }
    }
}

/// `POST /api/releases/{id}/cover` haalt de hoes (opnieuw) op bij Discogs.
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

async fn api_search(State(s): State<AppState>, Query(p): Query<SearchQ>) -> Res<Json<Vec<discogs::Hit>>> {
    let mut hits = s.discogs.search(&p.barcode, &p.catno, &p.q).await?;
    let keys: Vec<_> = hits.iter().map(|h| (h.id, discogs::clean_hit(&h.title))).collect();
    let kast = db::in_kast(&s.db.lock().unwrap(), &keys)?;
    for (h, k) in hits.iter_mut().zip(kast) {
        h.in_kast = k;
    }
    Ok(Json(hits))
}

async fn api_img(State(s): State<AppState>, Query(p): Query<ImgQ>) -> Res<Response> {
    let (bytes, ct) = s.discogs.image(&p.url).await?;
    Ok(([(CONTENT_TYPE, ct), (CACHE_CONTROL, "public, max-age=86400".to_string())], bytes).into_response())
}

/// De pagina met het versienummer uit Cargo.toml: in de voettekst en in de adressen van style.css, thema.js en app.js.
/// Door dat laatste haalt een browser of proxy met een cache na een update altijd de nieuwe bestanden op.
fn index_html() -> String {
    include_str!("../static/index.html").replace("{{VERSIE}}", env!("CARGO_PKG_VERSION"))
}

const NO_CACHE: (axum::http::HeaderName, &str) = (CACHE_CONTROL, "no-cache");

async fn index() -> impl IntoResponse {
    ([NO_CACHE], Html(index_html()))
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

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/style.css", get(css))
        .route("/thema.js", get(thema))
        .route("/app.js", get(js))
        .route("/zxing.min.js", get(zxing))
        .route("/fonts/{name}", get(font))
        .route("/api/health", get(gezondheid::api_health))
        .route("/api/releases", get(api_list).post(api_add))
        .route("/api/releases/{id}", get(api_get).patch(api_patch).delete(api_delete))
        .route("/api/releases/{id}/cover", post(api_cover))
        .route("/api/random", get(api_random))
        .route("/api/export", get(backup::api_export))
        .route("/api/backups", get(nacht::api_list))
        .route("/api/backups/{name}", get(nacht::api_download))
        .route("/api/import", post(backup::api_upload))
        .route("/api/import/{id}", post(backup::api_apply).delete(backup::api_cancel))
        .route("/api/discogs/search", get(api_search))
        .route("/api/discogs/img", get(api_img))
        .nest_service("/covers", ServeDir::new(&state.covers))
        .layer(middleware::from_fn(fout::altijd_json))
        .layer(middleware::from_fn(kop::beveiliging))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Zet de mappen en de database klaar en start de server; een fout hier betekent dat de app niet kan draaien.
async fn start() -> Result<(), String> {
    let data = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".into()));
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
        covers,
        tmp,
        pending: Default::default(),
        nacht: Arc::new(nacht),
    };
    tokio::spawn(nacht::bewaak(state.clone()));

    let bind = env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&bind).await.map_err(|e| format!("luisteren op {bind} mislukt: {e}"))?;
    tracing::info!("Platenkast {} luistert op http://{bind}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, router(state)).await.map_err(|e| format!("de webserver is gestopt: {e}"))
}

#[tokio::main]
async fn main() -> ExitCode {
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
        let html = super::index_html();
        assert!(html.contains(concat!("Platenkast versie ", env!("CARGO_PKG_VERSION"))));
        assert!(html.contains(concat!("/style.css?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains(concat!("/thema.js?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains(concat!("/app.js?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(!html.contains("{{"));
    }
}
