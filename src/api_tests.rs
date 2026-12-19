//! Tests van de API over echte HTTP-verbindingen.

use crate::{db, discogs::Discogs, nacht::Nacht, router, AppState};
use reqwest::{Method, Response};
use serde_json::Value;
use std::sync::{Arc, Mutex};

struct Server {
    basis: String,
    http: reqwest::Client,
    state: AppState,
    cookie: String,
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
            slot: Default::default(),
            naam: "Platenkast".into(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let basis = format!("http://{}", listener.local_addr().unwrap());
        let app = router(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { basis, http: reqwest::Client::builder().no_proxy().build().unwrap(), state, cookie: String::new(), _dir: dir }
    }
    /// Een server met wachtwoord, waarop de cookie al klaarstaat.
    async fn ingelogd() -> Self {
        let mut s = Self::start().await;
        let r = s.vraag(Method::POST, "/api/v1/wachtwoord", Some(WACHTWOORD)).await;
        assert_eq!(r.status(), 204);
        s.cookie = cookie(&r);
        s
    }
    async fn vraag(&self, m: Method, pad: &str, json: Option<&'static str>) -> Response {
        let mut r = self.http.request(m, format!("{}{pad}", self.basis)).header("x-platenkast", "1").header("cookie", &self.cookie);
        if let Some(b) = json {
            r = r.header("content-type", "application/json").body(b);
        }
        r.send().await.unwrap()
    }
    fn sql(&self, sql: &str) {
        self.state.db.lock().unwrap().execute_batch(sql).unwrap();
    }
}

const WACHTWOORD: &str = r#"{"wachtwoord":"lang genoeg"}"#;

/// `naam=waarde` uit de cookie van een antwoord.
fn cookie(r: &Response) -> String {
    r.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string()
}

#[tokio::test]
async fn fouten_hebben_altijd_dezelfde_vorm() {
    let s = Server::ingelogd().await;
    for (m, pad, body, status, code) in [
        (Method::GET, "/api/v1/releases/999", None, 404, "niet_gevonden"),
        (Method::GET, "/api/v1/bestaat-niet", None, 404, "niet_gevonden"),
        (Method::GET, "/api/v1/releases/abc", None, 400, "ongeldig_verzoek"),
        (Method::GET, "/api/v1/releases?limit=x", None, 400, "ongeldig_verzoek"),
        (Method::POST, "/api/v1/releases", Some("{kapot"), 400, "ongeldig_verzoek"),
        (Method::POST, "/api/v1/releases", Some("{}"), 422, "ongeldig_verzoek"),
        (Method::POST, "/api/v1/releases", None, 415, "verkeerd_type"),
        (Method::PUT, "/api/v1/releases", None, 405, "methode_niet_toegestaan"),
        (Method::GET, "/api/v1/discogs/search?q=x", None, 503, "niet_beschikbaar"),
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
    let s = Server::ingelogd().await;
    s.sql("DROP TABLE tracks");
    let r = s.vraag(Method::GET, "/api/v1/releases", None).await;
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
    let s = Server::ingelogd().await;
    for pad in ["/", "/app.js", "/thema.js", "/api/v1/releases", "/api/v1/bestaat-niet", "/covers/geen.jpg"] {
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

/// Het logo staat ook op het inlogscherm, en een telefoon haalt het pictogram op zonder cookie.
#[tokio::test]
async fn logo_zonder_login() {
    let s = Server::start().await;
    let html = include_str!("../static/index.html");
    for (naam, soort) in [("logo.webp", "image/webp"), ("tabblad.png", "image/png"), ("beginscherm.png", "image/png")] {
        let pad = format!("/logo/{naam}");
        assert!(html.contains(&format!("{pad}?v={{{{VERSIE}}}}")), "{pad} staat niet op de pagina");
        let r = s.vraag(Method::GET, &pad, None).await;
        assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, soort), "{pad}");
    }
    assert_eq!(s.vraag(Method::GET, "/logo/bestaat-niet.png", None).await.status(), 404);
}

/// Loopt alle adressen uit de beschrijving langs: alleen deze mogen zonder login.
#[tokio::test]
async fn alles_vraagt_om_een_login() {
    let s = Server::start().await;
    let open = ["GET /api/health", "GET /api/v1/login", "POST /api/v1/login", "POST /api/v1/wachtwoord"];
    let spec = serde_json::to_value(crate::api().1).unwrap();
    let mut adressen = vec![];
    for (pad, methodes) in spec["paths"].as_object().unwrap() {
        adressen.extend(methodes.as_object().unwrap().keys().map(|m| (m.to_uppercase(), pad.clone())));
    }
    assert!(adressen.len() > 20);
    for pad in ["/covers/x.jpg", "/api/v1/openapi.json", "/api/releases", "/zxing.min.js", "/bestaat-niet"] {
        adressen.push(("GET".into(), pad.into()));
    }
    let mut namen = std::collections::HashSet::new();
    for (pad, methodes) in spec["paths"].as_object().unwrap() {
        for (m, o) in methodes.as_object().unwrap() {
            assert!(namen.insert(o["operationId"].to_string()), "{m} {pad}: naam dubbel");
            assert!(o["responses"].as_object().unwrap().values().all(|r| r["description"].is_string()), "{m} {pad}: antwoord zonder uitleg");
            for p in o["parameters"].as_array().into_iter().flatten() {
                let in_pad = pad.contains(&format!("{{{}}}", p["name"].as_str().unwrap()));
                assert_eq!(p["in"] == "path", in_pad, "{m} {pad}: {}", p["name"]);
            }
        }
    }
    let doc = include_str!("../docs/API.md");
    for (m, pad) in adressen {
        let regel = format!("{m} {pad}");
        if spec["paths"].get(&pad).is_some() {
            assert!(doc.contains(&format!("`{regel}`")), "{regel} ontbreekt in docs/API.md");
        }
        let status = s.vraag(m.parse().unwrap(), &pad.replace("{id}", "1").replace("{name}", "x"), None).await.status();
        assert_eq!(status != 401, open.contains(&regel.as_str()), "{regel}: {status}");
    }
}

#[tokio::test]
async fn inloggen_wijzigen_en_uitloggen() {
    let mut s = Server::start().await;
    let lijst = "/api/v1/releases";
    assert_eq!(s.vraag(Method::POST, "/api/v1/login", Some(WACHTWOORD)).await.status(), 409, "nog niets ingesteld");
    assert_eq!(s.vraag(Method::POST, "/api/v1/wachtwoord", Some(r#"{"wachtwoord":"te kort"}"#)).await.status(), 400);
    let r = s.vraag(Method::POST, "/api/v1/wachtwoord", Some(WACHTWOORD)).await;
    let kop = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(kop.contains("HttpOnly") && kop.contains("SameSite=Strict") && !kop.contains("Secure"), "{kop}");
    let eerste = cookie(&r);
    assert_eq!(s.vraag(Method::POST, "/api/v1/wachtwoord", Some(WACHTWOORD)).await.status(), 409, "kan maar één keer");

    assert_eq!(s.vraag(Method::POST, "/api/v1/login", Some(r#"{"wachtwoord":"iets anders"}"#)).await.status(), 403);
    let tweede = cookie(&s.vraag(Method::POST, "/api/v1/login", Some(WACHTWOORD)).await);
    assert_ne!(eerste, tweede);
    for c in [&eerste, &tweede] {
        s.cookie = c.clone();
        assert_eq!(s.vraag(Method::GET, lijst, None).await.status(), 200);
    }

    // Wijzigen op het tweede apparaat logt het eerste uit.
    let r = s.vraag(Method::PUT, "/api/v1/wachtwoord", Some(r#"{"huidig":"lang genoeg","nieuw":"nog veel langer"}"#)).await;
    assert_eq!(r.status(), 204);
    let derde = cookie(&r);
    s.cookie = eerste;
    assert_eq!(s.vraag(Method::GET, lijst, None).await.status(), 401);
    assert_eq!(s.vraag(Method::POST, "/api/v1/login", Some(WACHTWOORD)).await.status(), 403, "het oude wachtwoord");
    s.cookie = derde;
    assert_eq!(s.vraag(Method::GET, lijst, None).await.status(), 200);
    assert_eq!(s.vraag(Method::DELETE, "/api/v1/login", None).await.status(), 204);
    assert_eq!(s.vraag(Method::GET, lijst, None).await.status(), 401);
}

#[tokio::test]
async fn raden_wordt_afgeremd() {
    let s = Server::ingelogd().await;
    for _ in 0..5 {
        assert_eq!(s.vraag(Method::POST, "/api/v1/login", Some(r#"{"wachtwoord":"fout fout fout"}"#)).await.status(), 403);
    }
    assert_eq!(s.vraag(Method::POST, "/api/v1/login", Some(WACHTWOORD)).await.status(), 429, "ook het goede moet wachten");
    assert_eq!(s.vraag(Method::GET, "/api/v1/releases", None).await.status(), 200, "wie al is ingelogd merkt niets");
}

#[tokio::test]
async fn https_en_vreemde_sites() {
    let s = Server::ingelogd().await;
    let adres = format!("{}/api/v1/login", s.basis);
    // Zonder de eigen header, zoals een formulier op een andere site.
    let r = s.http.post(&adres).header("cookie", &s.cookie).body("x").send().await.unwrap();
    assert_eq!(r.status(), 403);
    let r = s.http.post(&adres).header("x-platenkast", "1").header("x-forwarded-proto", "https")
        .header("content-type", "application/json").body(WACHTWOORD).send().await.unwrap();
    let kop = r.headers()["set-cookie"].to_str().unwrap();
    assert!(kop.starts_with("__Host-platenkast=") && kop.contains("; Secure") && kop.contains("Path=/;"), "{kop}");
}

#[tokio::test]
async fn caches_bewaren_niets_van_achter_de_login() {
    let s = Server::ingelogd().await;
    std::fs::write(s.state.covers.join("x.jpg"), "x").unwrap();
    for (pad, waarde) in [("/api/v1/releases", "no-store"), ("/covers/x.jpg", "private")] {
        let r = s.vraag(Method::GET, pad, None).await;
        assert_eq!((r.status().as_u16(), r.headers()["cache-control"].to_str().unwrap()), (200, waarde));
    }
}
