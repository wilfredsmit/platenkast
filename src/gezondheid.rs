//! `GET /api/health`: draait de app en geeft de database antwoord?

use crate::{db, AppState};
use axum::{
    extract::State,
    http::{header::CACHE_CONTROL, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::time::Duration;

const WACHTTIJD: Duration = Duration::from_secs(5);

/// 200 als alles werkt, 503 bij een storing. Discogs telt niet mee: zonder Discogs blijft je collectie bruikbaar.
#[utoipa::path(get, path = "/api/health", tag = "status", security(()), responses((status = 200, body = serde_json::Value, description = "Alles werkt"), (status = 503, body = serde_json::Value, description = "De database is in storing")))]
pub async fn api_health(State(s): State<AppState>) -> Response {
    let conn = s.db.clone();
    let vraag = tokio::task::spawn_blocking(move || {
        let conn = conn.lock().map_err(|_| "een eerdere bewerking is vastgelopen; herstart de service".to_string())?;
        db::controle(&conn).map_err(|e| e.to_string())
    });
    let uitkomst = match tokio::time::timeout(WACHTTIJD, vraag).await {
        Ok(Ok(u)) => u,
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(format!("geen antwoord binnen {} seconden", WACHTTIJD.as_secs())),
    };
    let mut body = json!({
        "status": "ok",
        "versie": env!("CARGO_PKG_VERSION"),
        "database": { "status": "ok" },
        "discogs": { "token_ingesteld": s.discogs.heeft_token() },
    });
    let status = match uitkomst {
        Ok(v) => {
            body["database"]["versie"] = v.into();
            StatusCode::OK
        }
        Err(e) => {
            tracing::error!("health-check: database in storing: {e}");
            body["status"] = "storing".into();
            body["database"]["status"] = "storing".into();
            body["error"] = "De database van Platenkast geeft geen antwoord. Kijk in het logboek van de server.".into();
            body["code"] = "database_storing".into();
            StatusCode::SERVICE_UNAVAILABLE
        }
    };
    (status, [(CACHE_CONTROL, "no-store")], Json(body)).into_response()
}
