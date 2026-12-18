mod backup;
mod db;
mod discogs;

use axum::{
    extract::{Path, Query, State},
    http::{header::{CACHE_CONTROL, CONTENT_TYPE}, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::json;
use std::{
    env,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tower_http::{services::ServeDir, trace::TraceLayer};

const MEDIA: [&str; 4] = ["CD", "LP", "Digital", "Overig"];

pub struct AppError(StatusCode, String);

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

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

type Res<T> = Result<T, AppError>;

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
    discogs: Arc<discogs::Discogs>,
    covers: PathBuf,
    tmp: PathBuf,
    pending: backup::Pending,
}

#[derive(Deserialize)]
struct ListQ {
    #[serde(default)]
    q: String,
    #[serde(default)]
    medium: String,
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

async fn api_add(State(s): State<AppState>, Json(req): Json<AddReq>) -> Res<(StatusCode, Json<db::Release>)> {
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

    if let Some(url) = discogs::cover_url(&v) {
        match s.discogs.image(&url).await {
            Ok((bytes, ct)) => {
                let ext = if ct.contains("png") { "png" } else { "jpg" };
                let name = format!("{}.{ext}", req.discogs_id);
                tokio::fs::write(s.covers.join(&name), bytes).await?;
                new.cover = Some(name);
            }
            Err(e) => tracing::warn!("cover niet opgehaald: {}", e.1),
        }
    }

    let rel = {
        let mut conn = s.db.lock().unwrap();
        let id = db::insert(&mut conn, &new)?;
        db::get(&conn, id)?.ok_or_else(|| AppError::new(500, "Opslaan mislukt"))?
    };
    Ok((StatusCode::CREATED, Json(rel)))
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
    Ok(Json(s.discogs.search(&p.barcode, &p.catno, &p.q).await?))
}

async fn api_img(State(s): State<AppState>, Query(p): Query<ImgQ>) -> Res<Response> {
    let (bytes, ct) = s.discogs.image(&p.url).await?;
    Ok(([(CONTENT_TYPE, ct), (CACHE_CONTROL, "public, max-age=86400".to_string())], bytes).into_response())
}

/// De pagina met het versienummer uit Cargo.toml: in de voettekst en in de adressen van style.css en app.js.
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

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let data = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".into()));
    let covers = data.join("covers");
    std::fs::create_dir_all(&covers).expect("kan DATA_DIR niet aanmaken");
    // Tijdelijke export- en importbestanden; resten van een vorige keer opruimen.
    let tmp = data.join("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("kan map voor tijdelijke bestanden niet aanmaken");
    let conn = db::init(&data.join("platenkast.db")).expect("database openen mislukt");

    let token = env::var("DISCOGS_TOKEN").ok().filter(|t| !t.trim().is_empty());
    if token.is_none() {
        tracing::warn!("DISCOGS_TOKEN ontbreekt: zoeken en toevoegen via Discogs werkt pas als die is ingesteld");
    }

    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        discogs: Arc::new(discogs::Discogs::new(token)),
        covers: covers.clone(),
        tmp,
        pending: Default::default(),
    };

    let app = Router::new()
        .route("/", get(index))
        .route("/style.css", get(css))
        .route("/app.js", get(js))
        .route("/zxing.min.js", get(zxing))
        .route("/fonts/{name}", get(font))
        .route("/api/releases", get(api_list).post(api_add))
        .route("/api/releases/{id}", get(api_get).patch(api_patch).delete(api_delete))
        .route("/api/random", get(api_random))
        .route("/api/export", get(backup::api_export))
        .route("/api/import", post(backup::api_upload))
        .route("/api/import/{id}", post(backup::api_apply).delete(backup::api_cancel))
        .route("/api/discogs/search", get(api_search))
        .route("/api/discogs/img", get(api_img))
        .nest_service("/covers", ServeDir::new(covers))
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let bind = env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&bind).await.expect("poort in gebruik?");
    tracing::info!("Platenkast luistert op http://{bind}");
    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    #[test]
    fn versie_staat_op_de_pagina() {
        let html = super::index_html();
        assert!(html.contains(concat!("Platenkast versie ", env!("CARGO_PKG_VERSION"))));
        assert!(html.contains(concat!("/style.css?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(html.contains(concat!("/app.js?v=", env!("CARGO_PKG_VERSION"), "\"")));
        assert!(!html.contains("{{"));
    }
}
