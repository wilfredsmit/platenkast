//! Tests van de API over echte HTTP-verbindingen.

use crate::{db, discogs::Discogs, nacht::Nacht, router, AppState};
use reqwest::{Method, Response};
use serde_json::Value;
use std::sync::{Arc, Mutex};

struct Server {
    basis: String,
    http: reqwest::Client,
    state: AppState,
    _dir: tempfile::TempDir,
}

impl Server {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::init(&dir.path().join("test.db"), &dir.path().join("backups")).unwrap();
        let state = AppState {
            db: Arc::new(Mutex::new(conn)),
            discogs: Arc::new(Discogs::new(None)),
            covers: dir.path().to_path_buf(),
            tmp: dir.path().to_path_buf(),
            pending: Default::default(),
            nacht: Arc::new(Nacht::uit_omgeving(dir.path())),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let basis = format!("http://{}", listener.local_addr().unwrap());
        let app = router(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { basis, http: reqwest::Client::builder().no_proxy().build().unwrap(), state, _dir: dir }
    }
    async fn vraag(&self, m: Method, pad: &str, json: Option<&'static str>) -> Response {
        let mut r = self.http.request(m, format!("{}{pad}", self.basis));
        if let Some(b) = json {
            r = r.header("content-type", "application/json").body(b);
        }
        r.send().await.unwrap()
    }
    fn sql(&self, sql: &str) {
        self.state.db.lock().unwrap().execute_batch(sql).unwrap();
    }
}

#[tokio::test]
async fn fouten_hebben_altijd_dezelfde_vorm() {
    let s = Server::start().await;
    for (m, pad, body, status, code) in [
        (Method::GET, "/api/releases/999", None, 404, "niet_gevonden"),
        (Method::GET, "/api/bestaat-niet", None, 404, "niet_gevonden"),
        (Method::GET, "/api/releases/abc", None, 400, "ongeldig_verzoek"),
        (Method::GET, "/api/releases?limit=x", None, 400, "ongeldig_verzoek"),
        (Method::POST, "/api/releases", Some("{kapot"), 400, "ongeldig_verzoek"),
        (Method::POST, "/api/releases", Some("{}"), 422, "ongeldig_verzoek"),
        (Method::POST, "/api/releases", None, 415, "verkeerd_type"),
        (Method::PUT, "/api/releases", None, 405, "methode_niet_toegestaan"),
        (Method::GET, "/api/discogs/search?q=x", None, 503, "niet_beschikbaar"),
    ] {
        let r = s.vraag(m, pad, body).await;
        assert_eq!(r.status(), status, "{pad}");
        assert_eq!(r.headers().contains_key("allow"), status == 405, "{pad}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], code, "{pad}");
        assert!(v["error"].as_str().is_some_and(|e| !e.is_empty()), "{pad}");
    }
}

#[tokio::test]
async fn interne_fout_lekt_geen_details() {
    let s = Server::start().await;
    s.sql("DROP TABLE tracks");
    let r = s.vraag(Method::GET, "/api/releases", None).await;
    assert_eq!(r.status(), 500);
    let v: Value = r.json().await.unwrap();
    assert!(!v.to_string().contains("tracks"), "{v}");
    assert!(v["error"].as_str().unwrap().contains(v["foutnummer"].as_str().unwrap()));
}

#[tokio::test]
async fn health() {
    let s = Server::start().await;
    let r = s.vraag(Method::GET, "/api/health", None).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["status"], "ok");
    assert_eq!(v["versie"], env!("CARGO_PKG_VERSION"));
    assert!(v["database"]["versie"].as_i64().unwrap() >= 1);
    assert_eq!(v["discogs"]["token_ingesteld"], false);

    s.sql("DROP TABLE tracks");
    let r = s.vraag(Method::GET, "/api/health", None).await;
    assert_eq!(r.status(), 503);
    let v: Value = r.json().await.unwrap();
    assert_eq!((&v["status"], &v["code"]), (&"storing".into(), &"database_storing".into()));
    assert!(!v.to_string().contains("tracks"));
}

#[tokio::test]
async fn koppen_op_elk_antwoord() {
    let s = Server::start().await;
    for pad in ["/", "/app.js", "/thema.js", "/api/releases", "/api/bestaat-niet", "/covers/geen.jpg"] {
        let r = s.vraag(Method::GET, pad, None).await;
        let h = r.headers();
        assert!(h["content-security-policy"].to_str().unwrap().contains("frame-ancestors 'none'"), "{pad}");
        assert_eq!(h["x-content-type-options"], "nosniff", "{pad}");
        assert!(h.contains_key("referrer-policy") && h.contains_key("permissions-policy"), "{pad}");
    }
}

/// De CSP blokkeert scripts en stijl in de pagina zelf; die horen dus in eigen bestanden.
#[test]
fn geen_inline_code() {
    let html = include_str!("../static/index.html");
    assert!(!html.contains("<script>") && !html.contains("<style") && !html.contains("style=") && !html.contains("onclick="));
    assert!(!include_str!("../static/app.js").contains("style: '"));
}
