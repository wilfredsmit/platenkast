//! Tests van de API over echte HTTP-verbindingen.

use crate::{apple::Apple, db, discogs::Discogs, nacht::Nacht, router, wiki::Wiki, AppState};
use reqwest::{Method, Response};
use serde_json::Value;
use std::{sync::{Arc, Mutex}, time::Duration};

struct Server {
    basis: String,
    http: reqwest::Client,
    state: AppState,
    cookie: String,
    _dir: tempfile::TempDir,
}

impl Server {
    async fn start() -> Self {
        Self::met_apple(Apple::nieuw(None, String::new(), Duration::ZERO)).await
    }
    async fn met_apple(apple: Apple) -> Self {
        Self::met(apple, Discogs::new(None), Wiki::nieuw(false, String::new(), String::new())).await
    }
    async fn met(apple: Apple, discogs: Discogs, wiki: Wiki) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::init(&dir.path().join("test.db"), &dir.path().join("backups")).unwrap();
        let state = AppState {
            db: Arc::new(Mutex::new(conn)),
            discogs: Arc::new(discogs),
            apple: Arc::new(apple),
            wiki: Arc::new(wiki),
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

/// Na een uur verlengt de app de cookie; dat mag een nieuwe sessie of het uitloggen niet ongedaan maken.
#[tokio::test]
async fn verlengen_vervangt_geen_nieuwe_cookie() {
    let mut s = Server::ingelogd().await;
    let cookies = |r: &Response| r.headers().get_all("set-cookie").iter().map(|c| c.to_str().unwrap().to_string()).collect::<Vec<_>>();
    let ouder = "UPDATE sessies SET gebruikt = gebruikt - 7200";

    s.sql(ouder);
    let c = cookies(&s.vraag(Method::GET, "/api/v1/releases", None).await);
    assert!(c.len() == 1 && c[0].starts_with(&s.cookie), "gewoon verlengd: {c:?}");

    s.sql(ouder);
    let r = s.vraag(Method::PUT, "/api/v1/wachtwoord", Some(r#"{"huidig":"lang genoeg","nieuw":"nog veel langer"}"#)).await;
    assert_eq!((r.status().as_u16(), cookies(&r).len()), (204, 1));
    s.cookie = cookie(&r);
    assert_eq!(s.vraag(Method::GET, "/api/v1/releases", None).await.status(), 200);

    s.sql(ouder);
    let c = cookies(&s.vraag(Method::DELETE, "/api/v1/login", None).await);
    assert!(c.len() == 1 && c[0].contains("Max-Age=0"), "{c:?}");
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

/// Wordt één keer uitgevoerd terwijl de app op een antwoord van Apple wacht.
type Ingreep = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

/// Een nagemaakte zoekdienst van Apple: twee albums onder één barcode, en losse nummers.
async fn nep_apple(ingreep: Ingreep) -> (String, Arc<Mutex<Vec<String>>>) {
    use axum::{extract::{RawQuery, State}, http::{StatusCode, Uri}, response::IntoResponse, Router};
    let lied = |album: i64, id: i64, naam: &str, sec: i64| {
        serde_json::json!({"wrapperType": "track", "kind": "song", "collectionId": album, "trackId": id, "trackName": naam,
            "artistName": "Band", "trackTimeMillis": sec * 1000, "isStreamable": true})
    };
    let album = |id: i64, naam: &str, n: i64| {
        serde_json::json!({"wrapperType": "collection", "collectionId": id, "collectionName": naam, "artistName": "Band", "trackCount": n,
            "releaseDate": "1994-05-10T07:00:00Z"})
    };
    let gewoon = vec![album(10, "Plaat (2024 Remaster)", 2), lied(10, 101, "Een (2024 Remaster)", 180), lied(10, 102, "Twee (2024 Remaster)", 200)];
    let ruim = vec![album(20, "Plaat (Deluxe Edition)", 3), lied(20, 201, "Een", 180), lied(20, 202, "Een (Live)", 190), lied(20, 203, "Twee", 200)];
    let gezien: Arc<Mutex<Vec<String>>> = Default::default();
    let app = Router::new().fallback(move |State(g): State<Arc<Mutex<Vec<String>>>>, uri: Uri, RawQuery(q): RawQuery| {
        let (gewoon, ruim) = (gewoon.clone(), ruim.clone());
        let los = lied(30, 303, "Drie", 221);
        let q = format!("{}?{}", uri.path(), q.unwrap_or_default());
        g.lock().unwrap().push(q.clone());
        if let Some(doe) = ingreep.lock().unwrap().take() {
            doe();
        }
        async move {
            let v = if q.contains("upc=0123456789012") { [ruim, gewoon].concat() }
                else if q.contains("storing") { return StatusCode::FORBIDDEN.into_response() }
                else if q.contains("onbegrepen") { return StatusCode::BAD_REQUEST.into_response() }
                else if q.contains("id=20&") { ruim }
                else if q.contains("id=10&") { gewoon }
                else if q.contains("entity=song") && q.contains("drie") { vec![los] }
                else if q.contains("entity=album") && q.contains("plaat") { vec![gewoon[0].clone()] }
                else { vec![] };
            axum::Json(serde_json::json!({"resultCount": v.len(), "results": v})).into_response()
        }
    }).with_state(gezien.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let basis = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (basis, gezien)
}

async fn met_nep_apple() -> (Server, Arc<Mutex<Vec<String>>>) {
    let (s, gezien, _) = met_ingreep().await;
    (s, gezien)
}

async fn met_ingreep() -> (Server, Arc<Mutex<Vec<String>>>, Ingreep) {
    let ingreep = Ingreep::default();
    let (basis, gezien) = nep_apple(ingreep.clone()).await;
    let mut s = Server::met_apple(Apple::nieuw(Some("nl".into()), basis, Duration::ZERO)).await;
    s.cookie = cookie(&s.vraag(Method::POST, "/api/v1/wachtwoord", Some(WACHTWOORD)).await);
    (s, gezien, ingreep)
}

const DRIE_NUMMERS: &str = "INSERT INTO tracks (release_id, position, title, duration) VALUES (1, '1', 'Een', '3:00'), (1, '2', 'Twee', '3:20'), (1, '3', 'Drie', '3:40');";

async fn doe_alles(s: &Server) {
    while crate::apple::stap(&s.state, false).await.unwrap_or_else(|e| panic!("{}", e.1)) {}
}

#[tokio::test]
async fn apple_opzoeken_en_corrigeren() {
    let (s, gezien) = met_nep_apple().await;
    s.sql(&format!("INSERT INTO releases (id, title, artist, barcode) VALUES (1, 'Plaat', 'Band', '0 123456-789012'); {DRIE_NUMMERS}"));
    let album = || async { s.vraag(Method::GET, "/api/v1/releases/1", None).await.json::<Value>().await.unwrap() };
    assert!(album().await["apple"].is_null(), "nog niet opgezocht");
    doe_alles(&s).await;

    let v = album().await;
    assert_eq!((&v["apple"]["stand"], &v["apple"]["album_id"]), (&"gevonden".into(), &10.into()), "de gewone uitgave, niet de luxe");
    assert_eq!(v["tracks"][1]["apple"]["url"], "https://music.apple.com/nl/album/10?i=102");
    assert_eq!(v["tracks"][2]["apple"]["url"], "https://music.apple.com/nl/album/30?i=303", "los gevonden");
    let aantal = gezien.lock().unwrap().len();
    assert_eq!(aantal, 2, "één keer op barcode, één los nummer");
    doe_alles(&s).await;
    assert_eq!(gezien.lock().unwrap().len(), aantal, "niets dubbel opzoeken");
    assert!(gezien.lock().unwrap().iter().all(|q| q.contains("country=nl")));

    // Zelf een ander album kiezen, via een link.
    let k: Value = s.vraag(Method::GET, "/api/v1/releases/1/apple?q=https%3A%2F%2Fmusic.apple.com%2Fnl%2Falbum%2Fx%2F20", None).await.json().await.unwrap();
    assert_eq!((&k[0]["album_id"], &k[0]["jaar"]), (&20.into(), &"1994".into()));
    let v: Value = s.vraag(Method::PUT, "/api/v1/releases/1/apple", Some(r#"{"album_id":20}"#)).await.json().await.unwrap();
    assert_eq!((&v["apple"]["handmatig"], &v["tracks"][0]["apple"]["id"], &v["tracks"][1]["apple"]["id"]), (&true.into(), &201.into(), &203.into()));
    assert_eq!(s.vraag(Method::PUT, "/api/v1/releases/1/apple", Some(r#"{"album_id":99}"#)).await.status(), 404);
    assert_eq!(album().await["apple"]["album_id"], 20, "een mislukte keuze verandert niets");

    let v: Value = s.vraag(Method::DELETE, "/api/v1/releases/1/apple", None).await.json().await.unwrap();
    assert!(v["apple"]["stand"] == "niets" && v["tracks"].as_array().unwrap().iter().all(|t| t["apple"].is_null()));
    doe_alles(&s).await;
    assert_eq!(album().await["apple"]["stand"], "niets", "losgekoppeld blijft losgekoppeld");
    let o: Value = s.vraag(Method::GET, "/api/v1/apple", None).await.json().await.unwrap();
    assert_eq!((&o["aan"], &o["albums"], o["nakijken"].as_array().unwrap().len()), (&true.into(), &1.into(), 0));
    assert!(s.vraag(Method::POST, "/api/v1/releases/1/apple", None).await.json::<Value>().await.unwrap()["apple"].is_null());
    doe_alles(&s).await;
    assert_eq!(album().await["apple"]["album_id"], 10);
    s.vraag(Method::DELETE, "/api/v1/releases/1", None).await;
    let rest: i64 = s.state.db.lock().unwrap().query_row("SELECT (SELECT COUNT(*) FROM apple_albums) + (SELECT COUNT(*) FROM apple_tracks)", [], |r| r.get(0)).unwrap();
    assert_eq!(rest, 0);
}

#[tokio::test]
async fn apple_twijfel_bevestigen() {
    let (s, _) = met_nep_apple().await;
    // Op naam gevonden, maar met maar twee van de drie nummers.
    s.sql(&format!("INSERT INTO releases (id, title, artist) VALUES (1, 'Plaat', 'The Band'), (2, 'Onbekend', 'Niemand'); {DRIE_NUMMERS}"));
    doe_alles(&s).await;
    let o: Value = s.vraag(Method::GET, "/api/v1/apple", None).await.json().await.unwrap();
    let rij = |i: usize| (o["nakijken"][i]["stand"].clone(), o["nakijken"][i]["nummers_gevonden"].clone());
    assert_eq!((rij(0), rij(1)), (("controleren".into(), 2.into()), ("niets".into(), 0.into())));
    let v: Value = s.vraag(Method::PUT, "/api/v1/releases/1/apple", Some(r#"{"album_id":10}"#)).await.json().await.unwrap();
    assert_eq!((&v["apple"]["stand"], &v["apple"]["handmatig"]), (&"gevonden".into(), &true.into()));
    doe_alles(&s).await;
    let v: Value = s.vraag(Method::GET, "/api/v1/releases/1", None).await.json().await.unwrap();
    assert_eq!(v["tracks"][2]["apple"]["id"], 303, "na bevestigen ook het losse nummer");
}

/// Los zoeken duurt lang; wat je intussen zelf kiest mag de achtergrondtaak niet overschrijven.
#[tokio::test]
async fn apple_eigen_keuze_wint_van_los_zoeken() {
    let (s, _, ingreep) = met_ingreep().await;
    s.sql(&format!("INSERT INTO releases (id, title, artist, barcode) VALUES (1, 'Plaat', 'Band', '0 123456-789012'); {DRIE_NUMMERS}"));
    let album = || async { s.vraag(Method::GET, "/api/v1/releases/1", None).await.json::<Value>().await.unwrap() };
    let kies = |stand: &'static str, album: Option<i64>| {
        let conn = s.state.db.clone();
        let k = db::Koppeling { stand, album: album.map(|a| (a, "Plaat".into(), "Band".into())), handmatig: true, ..Default::default() };
        *ingreep.lock().unwrap() = Some(Box::new(move || {
            db::apple_bewaar(&mut conn.lock().unwrap(), 1, "nl", &k, true).unwrap();
        }));
    };
    assert_eq!(crate::apple::stap(&s.state, false).await.ok(), Some(true));
    assert_eq!(album().await["apple"]["album_id"], 10);

    kies("gevonden", Some(20));
    assert_eq!(crate::apple::stap(&s.state, false).await.ok(), Some(true));
    let v = album().await;
    assert_eq!((&v["apple"]["album_id"], &v["apple"]["los_gezocht"]), (&20.into(), &false.into()));
    assert!(v["tracks"][2]["apple"].is_null(), "uitkomst van de vorige koppeling");

    kies("niets", None);
    assert_eq!(crate::apple::stap(&s.state, false).await.ok(), Some(true));
    let v = album().await;
    assert_eq!(v["apple"]["stand"], "niets");
    assert!(v["tracks"].as_array().unwrap().iter().all(|t| t["apple"].is_null()));
}

/// SQLite geeft het nummer van een verwijderd album opnieuw uit, ook dat van de tracks.
#[tokio::test]
async fn apple_uitkomst_hoort_niet_bij_een_nieuw_album() {
    let (s, _, ingreep) = met_ingreep().await;
    s.sql(&format!("INSERT INTO releases (id, title, artist, barcode) VALUES (1, 'Plaat', 'Band', '0 123456-789012'); {DRIE_NUMMERS}"));
    let conn = s.state.db.clone();
    *ingreep.lock().unwrap() = Some(Box::new(move || {
        let sql = format!("DELETE FROM releases; INSERT INTO releases (id, title, artist) VALUES (1, 'Anders', 'Iemand'); {DRIE_NUMMERS}");
        conn.lock().unwrap().execute_batch(&sql).unwrap();
    }));
    assert_eq!(crate::apple::stap(&s.state, false).await.ok(), Some(true));
    let v: Value = s.vraag(Method::GET, "/api/v1/releases/1", None).await.json().await.unwrap();
    assert_eq!(v["title"], "Anders");
    assert!(v["apple"].is_null() && v["tracks"].as_array().unwrap().iter().all(|t| t["apple"].is_null()));
}

#[tokio::test]
async fn apple_storing_telt_niet_als_niet_gevonden() {
    let (s, _) = met_nep_apple().await;
    s.sql("INSERT INTO releases (id, title, artist) VALUES (1, 'storing', 'Band')");
    assert_eq!(crate::apple::stap(&s.state, false).await.err().unwrap().0, 429);
    assert!(s.vraag(Method::GET, "/api/v1/releases/1", None).await.json::<Value>().await.unwrap()["apple"].is_null());
    let r = s.vraag(Method::GET, "/api/v1/releases/1/apple?q=storing", None).await;
    assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()["code"].clone()), (429, "te_veel_verzoeken".into()));
    // Een vraag die Apple niet begrijpt houdt de rest niet op.
    s.sql("UPDATE releases SET title = 'onbegrepen'");
    doe_alles(&s).await;
    assert_eq!(s.vraag(Method::GET, "/api/v1/releases/1", None).await.json::<Value>().await.unwrap()["apple"]["stand"], "niets");
}

#[tokio::test]
async fn apple_uitgeschakeld() {
    let s = Server::ingelogd().await;
    s.sql("INSERT INTO releases (id, title) VALUES (1, 'x')");
    assert_eq!(s.vraag(Method::GET, "/api/v1/apple", None).await.json::<Value>().await.unwrap()["aan"], false);
    for (m, b) in [(Method::GET, None), (Method::PUT, Some(r#"{"album_id":1}"#)), (Method::POST, None), (Method::DELETE, None)] {
        assert_eq!(s.vraag(m, "/api/v1/releases/1/apple", b).await.status(), 503);
    }
}

/// Discogs met album 1 (twee artiesten), 2 (bestaat niet meer), 3 (geen artiesten) en 5 (storing).
async fn nep_discogs() -> (String, Arc<Mutex<Vec<String>>>) {
    use axum::{extract::State, http::{StatusCode, Uri}, response::IntoResponse, Router};
    let gezien: Arc<Mutex<Vec<String>>> = Default::default();
    let app = Router::new().fallback(|State(g): State<Arc<Mutex<Vec<String>>>>, uri: Uri| async move {
        g.lock().unwrap().push(uri.path().to_string());
        match uri.path() {
            "/releases/1" => axum::Json(serde_json::json!({"title": "Een", "artists": [
                {"id": 11, "name": "Band (2)", "join": "&"}, {"id": 12, "name": "Gast", "join": ""}]})).into_response(),
            "/releases/3" => axum::Json(serde_json::json!({"title": "Drie", "artists": []})).into_response(),
            "/releases/5" => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let basis = format!("http://{}", listener.local_addr().unwrap());
    let app = app.with_state(gezien.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (basis, gezien)
}

#[tokio::test]
async fn artiesten_van_bestaande_albums_aanvullen() {
    let (basis, gezien) = nep_discogs().await;
    let s = Server::met(Apple::nieuw(None, String::new(), Duration::ZERO), Discogs::met_basis(Some("token".into()), basis),
        Wiki::nieuw(false, String::new(), String::new())).await;
    s.sql("INSERT INTO releases (id, discogs_id, title) VALUES (1, 1, 'Een'), (2, 2, 'Twee'), (3, 3, 'Drie'), (4, NULL, 'Zelf');");
    let artiesten = |id| db::get(&s.state.db.lock().unwrap(), id).unwrap().unwrap().artiesten;

    // Hoort het nummer intussen bij een ander album, dan verandert er niets.
    db::artiesten_aangevuld(&mut s.state.db.lock().unwrap(), 1, 99, &[db::Artiest { id: 7, naam: "Fout".into() }]).unwrap();
    assert!(artiesten(1).is_empty());

    while crate::artiest::stap(&s.state, false).await.unwrap_or_else(|e| panic!("{}", e.1)) {}
    let a = |id: i64, naam: &str| db::Artiest { id, naam: naam.into() };
    assert_eq!(artiesten(1), [a(11, "Band"), a(12, "Gast")]);
    assert!(artiesten(2).is_empty() && artiesten(3).is_empty() && artiesten(4).is_empty());
    let mut v = gezien.lock().unwrap().clone();
    v.sort();
    assert_eq!(v, ["/releases/1", "/releases/2", "/releases/3"], "elk album één keer, zonder Discogs-nummer niet");

    // Een storing telt niet als "geen artiesten": het album komt later opnieuw aan de beurt.
    s.sql("INSERT INTO releases (id, discogs_id, title) VALUES (5, 5, 'Stuk');");
    assert_eq!(crate::artiest::stap(&s.state, false).await.err().unwrap().0, 502);
    assert_eq!(db::artiesten_volgende(&s.state.db.lock().unwrap(), false).unwrap(), Some((5, 5)));
}

#[tokio::test]
async fn artiestpagina() {
    let s = Server::ingelogd().await;
    s.sql("INSERT INTO releases (id, discogs_id, title, year) VALUES (1, 1, 'Later', 1990), (2, 2, 'Eerder', 1980), (3, 3, 'Ander', 1985); \
           INSERT INTO artiesten (discogs_id, naam) VALUES (11, 'Band'), (12, 'Gast'); \
           INSERT INTO release_artiesten VALUES (1, 0, 11), (2, 0, 11), (2, 1, 12), (3, 0, 12);");
    let v: Value = s.vraag(Method::GET, "/api/v1/artiesten/11", None).await.json().await.unwrap();
    assert_eq!(v["naam"], "Band");
    let titels: Vec<&str> = v["albums"].as_array().unwrap().iter().map(|a| a["title"].as_str().unwrap()).collect();
    assert_eq!(titels, ["Eerder", "Later"], "het oudste eerst, zonder albums van anderen");
    let album: Value = s.vraag(Method::GET, "/api/v1/releases/2", None).await.json().await.unwrap();
    assert_eq!(album["artiesten"], serde_json::json!([{"id": 11, "naam": "Band"}, {"id": 12, "naam": "Gast"}]));

    // Albums weg: de artiest blijft bestaan, zonder albums.
    s.sql("DELETE FROM releases WHERE id IN (1, 2)");
    let v: Value = s.vraag(Method::GET, "/api/v1/artiesten/11", None).await.json().await.unwrap();
    assert_eq!(v["albums"], serde_json::json!([]));
    assert_eq!(s.vraag(Method::GET, "/api/v1/artiesten/99", None).await.status(), 404);
}

/// Wikidata en Wikipedia. Artiest 11 heeft een Nederlands artikel, 12 alleen een Engels, 13 een Nederlandse
/// doorverwijspagina en een Engels artikel, 14 staat niet in Wikidata en 15 geeft een storing.
async fn nep_wiki() -> String {
    use axum::{extract::RawQuery, http::{StatusCode, Uri}, response::IntoResponse, Router};
    let app = Router::new().fallback(|uri: Uri, RawQuery(q): RawQuery| async move {
        let q = q.unwrap_or_default();
        let json = |v: Value| axum::Json(v).into_response();
        let pad = uri.path().to_string();
        if pad == "/w/api.php" && q.contains("list=search") {
            let item = ["11", "12", "13", "15"].into_iter().find(|n| q.ends_with(&format!("P1953%3D{n}&srlimit=1&srprop=&format=json")));
            return match item {
                Some("15") => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                Some(n) => json(serde_json::json!({"query": {"search": [{"title": format!("Q{n}")}]}})),
                None => json(serde_json::json!({"query": {"search": []}})),
            };
        }
        if pad == "/w/api.php" {
            let link = |t: &str| serde_json::json!({"title": t});
            let sites = match q.split("ids=").nth(1).and_then(|r| r.split('&').next()) {
                Some("Q11") => serde_json::json!({"nlwiki": link("Band (groep)"), "enwiki": link("Band (group)")}),
                Some("Q12") => serde_json::json!({"enwiki": link("Gast")}),
                Some("Q13") => serde_json::json!({"nlwiki": link("Derde"), "enwiki": link("Third")}),
                _ => serde_json::json!({}),
            };
            let item = q.split("ids=").nth(1).unwrap_or("").split('&').next().unwrap_or("").to_string();
            return json(serde_json::json!({"entities": {item: {"sitelinks": sites}}}));
        }
        let artikel = |item: &str, soort: &str, tekst: &str| json(serde_json::json!({"type": soort, "wikibase_item": item, "extract": tekst}));
        match pad.as_str() {
            "/nl/api/rest_v1/page/summary/Band%20(groep)" => artikel("Q11", "standard", "Band is een <b>groep</b>."),
            "/en/api/rest_v1/page/summary/Gast" => artikel("Q12", "standard", "Gast is a singer."),
            "/nl/api/rest_v1/page/summary/Derde" => artikel("Q13", "disambiguation", "Derde kan verwijzen naar:"),
            "/en/api/rest_v1/page/summary/Third" => artikel("Q13", "standard", "Third is a band."),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let basis = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    basis
}

#[tokio::test]
async fn artiesten_op_wikipedia() {
    let basis = nep_wiki().await;
    let wiki = Wiki::nieuw(true, basis.clone(), format!("{basis}/{{taal}}"));
    let mut s = Server::met(Apple::nieuw(None, String::new(), Duration::ZERO), Discogs::new(None), wiki).await;
    s.cookie = cookie(&s.vraag(Method::POST, "/api/v1/wachtwoord", Some(WACHTWOORD)).await);
    s.sql("INSERT INTO releases (id, discogs_id, title) VALUES (1, 1, 'Een'); \
           INSERT INTO artiesten (discogs_id, naam) VALUES (11, 'Band'), (12, 'Gast'), (13, 'Derde'), (14, 'Onbekend'), (194, 'Various'), (16, 'Zonder albums'); \
           INSERT INTO release_artiesten VALUES (1, 0, 11), (1, 1, 12), (1, 2, 13), (1, 3, 14), (1, 4, 194);");
    let s = &s;
    let pagina = |id: i64| async move {
        s.vraag(Method::GET, &format!("/api/v1/artiesten/{id}"), None).await.json::<Value>().await.unwrap()["wikipedia"].clone()
    };
    assert!(pagina(11).await.is_null(), "nog niet opgezocht");
    while crate::artiest::stap(&s.state, false).await.unwrap_or_else(|e| panic!("{}", e.1)) {}

    let w = pagina(11).await;
    assert_eq!((&w["taal"], &w["titel"], &w["tekst"]), (&"nl".into(), &"Band (groep)".into(), &"Band is een <b>groep</b>.".into()));
    assert_eq!(w["url"], "https://nl.wikipedia.org/wiki/Band_(groep)", "naar de echte Wikipedia, niet naar het testadres");
    assert_eq!(pagina(12).await["taal"], "en", "geen Nederlands artikel: dan het Engelse");
    assert_eq!(pagina(13).await["tekst"], "Third is a band.", "nooit een doorverwijspagina");
    assert!(pagina(14).await.is_null());
    let gezocht = |id: i64| -> bool {
        s.state.db.lock().unwrap().query_row("SELECT wiki_gezocht IS NOT NULL FROM artiesten WHERE discogs_id = ?1", [id], |r| r.get(0)).unwrap()
    };
    assert!(gezocht(14), "geen artikel wordt ook onthouden");
    assert!(!gezocht(194) && !gezocht(16), "Various en artiesten zonder albums niet");

    // Een storing telt nooit als "geen artikel".
    s.sql("INSERT INTO artiesten (discogs_id, naam) VALUES (15, 'Storing'); INSERT INTO release_artiesten VALUES (1, 5, 15);");
    assert_eq!(crate::artiest::stap(&s.state, false).await.err().unwrap().0, 502);
    assert!(!gezocht(15));

    // Na 90 dagen opnieuw.
    s.sql("DELETE FROM release_artiesten WHERE artiest_id = 15; UPDATE artiesten SET wiki_gezocht = datetime('now', '-91 days') WHERE discogs_id = 12;");
    assert_eq!(db::wiki_volgende(&s.state.db.lock().unwrap(), false).unwrap(), Some(12));
}
