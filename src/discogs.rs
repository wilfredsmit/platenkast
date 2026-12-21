use crate::db::{Artiest, InKast, NewRelease, Track};
use crate::AppError;
use reqwest::header::AUTHORIZATION;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

const DEFAULT_API: &str = "https://api.discogs.com";

#[derive(Serialize, utoipa::ToSchema)]
pub struct Hit {
    pub id: i64,
    pub title: String,
    pub year: String,
    pub thumb: String,
    pub formats: String,
    pub label: String,
    pub country: String,
    pub catno: String,
    /// Uitgaven van dit album die al in de collectie staan.
    pub in_kast: Vec<InKast>,
}

pub struct Discogs {
    http: reqwest::Client,
    token: Option<String>,
    base: String,
}

fn s(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").trim().to_string()
}

fn join_strs(v: &Value, sep: &str) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .collect::<Vec<_>>()
        .join(sep)
}

/// Discogs voegt "(2)" toe om gelijknamige artiesten/labels te onderscheiden.
fn clean(name: &str) -> String {
    let n = name.trim();
    if let Some(pos) = n.rfind(" (") {
        if let Some(num) = n[pos + 2..].strip_suffix(')') {
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                return n[..pos].trim().to_string();
            }
        }
    }
    n.to_string()
}

/// Titel uit de zoekresultaten ("Band (2)* - Album") zonder de toevoegingen van Discogs.
pub fn clean_hit(title: &str) -> String {
    let Some((namen, album)) = title.split_once(" - ") else { return title.to_string() };
    let namen: Vec<String> = namen.split(", ").map(|n| clean(n.trim_end_matches('*'))).collect();
    format!("{} - {album}", namen.join(", "))
}

fn artists(v: &Value) -> String {
    let Some(arr) = v.as_array() else { return String::new() };
    let mut out = String::new();
    for (i, a) in arr.iter().enumerate() {
        out.push_str(&clean(a["name"].as_str().unwrap_or("")));
        if i + 1 < arr.len() {
            match a["join"].as_str().map(str::trim).unwrap_or("") {
                "" | "," => out.push_str(", "),
                j => out.push_str(&format!(" {j} ")),
            }
        }
    }
    out
}

/// De artiesten met hun Discogs-nummer; ook "Various", dat een eigen nummer heeft.
fn artiesten(v: &Value) -> Vec<Artiest> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some(Artiest { id: a["id"].as_i64().filter(|i| *i > 0)?, naam: clean(a["name"].as_str()?) }))
        .collect()
}

fn track(t: &Value) -> Track {
    Track {
        position: s(t, "position"),
        title: s(t, "title"),
        duration: s(t, "duration"),
        artist: artists(&t["artists"]),
        ..Default::default()
    }
}

fn tracks(v: &Value) -> Vec<Track> {
    let mut out = vec![];
    for t in v["tracklist"].as_array().into_iter().flatten() {
        if t["type_"].as_str() == Some("heading") {
            continue;
        }
        match t["sub_tracks"].as_array().filter(|a| !a.is_empty()) {
            Some(subs) => out.extend(subs.iter().map(track)),
            None => out.push(track(t)),
        }
    }
    out.retain(|t| !t.title.is_empty());
    out
}

fn formats(v: &Value) -> (String, &'static str) {
    let mut parts: Vec<String> = vec![];
    let mut medium = "Overig";
    for f in v["formats"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("");
        parts.push(name.to_string());
        parts.extend(f["descriptions"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).map(String::from));
        if medium == "Overig" {
            medium = match name {
                "CD" | "CDr" => "CD",
                "Vinyl" => "LP",
                "File" => "Digital",
                _ => "Overig",
            };
        }
    }
    (parts.join(", "), medium)
}

pub fn cover_url(v: &Value) -> Option<String> {
    let imgs = v["images"].as_array()?;
    let pick = imgs.iter().find(|i| i["type"] == "primary").or_else(|| imgs.first())?;
    ["uri", "resource_url"]
        .iter()
        .filter_map(|k| pick[*k].as_str())
        .find(|u| !u.is_empty())
        .map(String::from)
}

pub fn parse_release(discogs_id: i64, v: &Value) -> NewRelease {
    let (formats, medium) = formats(v);
    let label0 = &v["labels"][0];
    let barcode = v["identifiers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["type"] == "Barcode")
        .map(|i| s(i, "value"))
        .unwrap_or_default();
    NewRelease {
        discogs_id,
        title: s(v, "title"),
        artist: artists(&v["artists"]),
        year: v["year"].as_i64().filter(|y| *y > 0),
        label: clean(&s(label0, "name")),
        catno: s(label0, "catno"),
        country: s(v, "country"),
        genres: join_strs(&v["genres"], ", "),
        styles: join_strs(&v["styles"], ", "),
        formats,
        medium: medium.to_string(),
        barcode,
        cover: None,
        notes: String::new(),
        artiesten: artiesten(&v["artists"]),
        tracks: tracks(v),
    }
}

fn allowed_img(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .map(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h == "discogs.com" || h.ends_with(".discogs.com")))
        .unwrap_or(false)
}

/// De oorzaak gaat naar het logboek, de gebruiker krijgt een leesbare melding.
fn mislukt(melding: &str, oorzaak: reqwest::Error) -> AppError {
    tracing::warn!("{melding}: {oorzaak:?}");
    AppError::new(502, melding)
}

impl Discogs {
    pub fn new(token: Option<String>) -> Self {
        Self::met_basis(token, std::env::var("DISCOGS_API_URL").unwrap_or_else(|_| DEFAULT_API.into()))
    }

    pub fn met_basis(token: Option<String>, base: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Platenkast/", env!("CARGO_PKG_VERSION"), " +self-hosted"))
            .timeout(Duration::from_secs(25))
            .build()
            .expect("HTTP-client");
        Self { http, token, base }
    }

    pub fn heeft_token(&self) -> bool {
        self.token.is_some()
    }

    fn get(&self, url: &str) -> Result<reqwest::RequestBuilder, AppError> {
        let token = self
            .token
            .as_ref()
            .ok_or_else(|| AppError::new(503, "DISCOGS_TOKEN is niet ingesteld op de server"))?;
        Ok(self.http.get(url).header(AUTHORIZATION, format!("Discogs token={token}")))
    }

    async fn send(rb: reqwest::RequestBuilder) -> Result<reqwest::Response, AppError> {
        let resp = rb.send().await.map_err(|e| mislukt("Discogs is niet bereikbaar; probeer het later opnieuw", e))?;
        match resp.status().as_u16() {
            200..=299 => Ok(resp),
            401 => Err(AppError::new(502, "Discogs weigerde de token (401); controleer DISCOGS_TOKEN")),
            404 => Err(AppError::new(404, "Niet gevonden op Discogs")),
            429 => Err(AppError::new(429, "Discogs-limiet bereikt; probeer het over een minuut opnieuw")),
            c => Err(AppError::new(502, format!("Discogs gaf status {c}"))),
        }
    }

    pub async fn search(&self, barcode: &str, catno: &str, q: &str) -> Result<Vec<Hit>, AppError> {
        let mut params: Vec<(&str, String)> = vec![("type", "release".into()), ("per_page", "12".into())];
        let barcode: String = barcode.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if !barcode.is_empty() {
            params.push(("barcode", barcode));
        }
        if !catno.trim().is_empty() {
            params.push(("catno", catno.trim().to_string()));
        }
        if !q.trim().is_empty() {
            params.push(("q", q.trim().to_string()));
        }
        if params.len() == 2 {
            return Err(AppError::new(400, "Geef een barcode, catalogusnummer of zoekterm op"));
        }
        let v: Value = Self::send(self.get(&format!("{}/database/search", self.base))?.query(&params))
            .await?
            .json()
            .await
            .map_err(|e| mislukt("Discogs gaf een ongeldig antwoord", e))?;
        Ok(v["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                Some(Hit {
                    id: r["id"].as_i64()?,
                    title: s(r, "title"),
                    year: s(r, "year"),
                    thumb: s(r, "thumb"),
                    formats: join_strs(&r["format"], ", "),
                    label: join_strs(&r["label"], ", "),
                    country: s(r, "country"),
                    catno: s(r, "catno"),
                    in_kast: vec![],
                })
            })
            .collect())
    }

    pub async fn release(&self, id: i64) -> Result<Value, AppError> {
        Self::send(self.get(&format!("{}/releases/{id}", self.base))?)
            .await?
            .json()
            .await
            .map_err(|e| mislukt("Discogs gaf een ongeldig antwoord", e))
    }

    /// Haalt een afbeelding op; alleen https-URL's op discogs.com zijn toegestaan.
    pub async fn image(&self, url: &str) -> Result<(Vec<u8>, String), AppError> {
        if !allowed_img(url) {
            return Err(AppError::new(400, "Alleen afbeeldingen van discogs.com zijn toegestaan"));
        }
        let resp = Self::send(self.get(url)?).await?;
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = resp.bytes().await.map_err(|e| mislukt("De afbeelding van Discogs kwam niet goed binnen", e))?;
        Ok((bytes.to_vec(), ct))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "title": "Voorbeeldalbum", "year": 1975, "country": "Netherlands",
            "artists": [{"id": 11, "name": "Band (2)", "join": "&"}, {"id": 12, "name": "Gast", "join": ""}, {"name": "Zonder nummer"}],
            "labels": [{"name": "Label (3)", "catno": "ABC 123"}],
            "genres": ["Rock"], "styles": ["Prog Rock"],
            "formats": [{"name": "Vinyl", "qty": "1", "descriptions": ["LP", "Album"]}],
            "identifiers": [{"type": "Barcode", "value": "5 099902 988524"}],
            "images": [{"type": "secondary", "uri": "https://i.discogs.com/b.jpg"},
                       {"type": "primary", "uri": "https://i.discogs.com/a.jpg"}],
            "tracklist": [
                {"position": "", "type_": "heading", "title": "Kant A", "duration": ""},
                {"position": "A1", "type_": "track", "title": "Eerste nummer", "duration": "3:21"},
                {"position": "A2", "type_": "index", "title": "Medley", "duration": "",
                 "sub_tracks": [{"position": "A2a", "title": "Deel een", "duration": "1:00"},
                                {"position": "A2b", "title": "Deel twee", "duration": "2:00"}]}
            ]
        })
    }

    #[test]
    fn parse_en_opslaan() {
        let v = sample();
        let n = parse_release(42, &v);
        assert_eq!(n.artist, "Band & Gast, Zonder nummer");
        let a = |id: i64, naam: &str| db::Artiest { id, naam: naam.into() };
        assert_eq!(n.artiesten, [a(11, "Band"), a(12, "Gast")]);
        assert_eq!(n.label, "Label");
        assert_eq!(n.medium, "LP");
        assert_eq!(n.formats, "Vinyl, LP, Album");
        assert_eq!(n.barcode, "5 099902 988524");
        assert_eq!(n.tracks.len(), 3);
        assert_eq!(cover_url(&v).as_deref(), Some("https://i.discogs.com/a.jpg"));

        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        db::setup(&c).unwrap();
        let id = db::insert(&mut c, &n).unwrap();
        assert!(db::find_by_discogs(&c, 42).unwrap().is_some());
        assert_eq!(db::get(&c, id).unwrap().unwrap().tracks.len(), 3);
        assert_eq!(db::get(&c, id).unwrap().unwrap().artiesten, n.artiesten);
        assert!(db::list(&c, "", "", "", 10, 0).unwrap().0[0].artiesten.is_empty(), "niet in lijsten");
        assert_eq!(db::list(&c, "deel twee", "", "", 10, 0).unwrap().1, 1);
        assert_eq!(db::list(&c, "", "CD", "", 10, 0).unwrap().1, 0);
        assert_eq!(db::list(&c, "", "", "", 10, 0).unwrap().1, 1);
        assert!(db::random(&c).unwrap().is_some());
        db::update(&c, id, Some("CD"), None).unwrap();
        assert_eq!(db::list(&c, "", "CD", "", 10, 0).unwrap().1, 1);
        assert!(db::delete(&c, id).unwrap().is_some());
        let tel = |t: &str| -> i64 { c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap() };
        assert_eq!((tel("tracks"), tel("release_artiesten"), tel("artiesten")), (0, 0, 2), "de artiesten zelf blijven");
    }

    #[test]
    fn zoeken_en_sorteren() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        db::setup(&c).unwrap();
        for (id, artist, title, year) in
            [(1, "Björk", "Homogenic", Some(1997)), (2, "The Beatles", "Abbey Road", Some(1969)), (3, "Abc", "Zonder jaar", None)]
        {
            let n = NewRelease {
                discogs_id: id, artist: artist.into(), title: title.into(), year,
                genres: if id == 1 { "Electronic".into() } else { String::new() },
                notes: if id == 2 { "Kast boven".into() } else { String::new() },
                ..Default::default()
            };
            db::insert(&mut c, &n).unwrap();
        }
        let ids = |q: &str, sort: &str| -> Vec<i64> {
            db::list(&c, q, "", sort, 10, 0).unwrap().0.iter().map(|r| r.discogs_id.unwrap()).collect()
        };
        assert_eq!(ids("BJÖRK", ""), [1]);
        assert_eq!(ids("bjork electronic", ""), [1]);
        assert_eq!(ids("beatles abbey road", ""), [2]);
        assert_eq!(ids("kast boven 1969", ""), [2]);
        assert!(ids("%", "").is_empty());
        assert_eq!(ids("", ""), [3, 1, 2]);
        assert_eq!(ids("", "nieuw"), [3, 2, 1]);
        assert_eq!(ids("", "titel"), [2, 1, 3]);
        assert_eq!(ids("", "jaar"), [2, 1, 3]);
        assert_eq!(ids("", "jaar-af"), [1, 2, 3]);

        let k = db::in_kast(&c, &[(1, "x".into()), (99, clean_hit("Beatles, The (2) - ?")), (99, clean_hit("The Beatles* - Abbey Road")), (5, "Abc".into())]).unwrap();
        assert!(k[0].len() == 1 && k[0][0].zelfde);
        assert!(k[1].is_empty() && k[3].is_empty());
        assert!(k[2].len() == 1 && !k[2][0].zelfde);
        assert_eq!(clean_hit("Band (2), Gast* - Album (3)"), "Band, Gast - Album (3)");
    }

    #[test]
    fn img_host_check() {
        assert!(allowed_img("https://i.discogs.com/x.jpg"));
        assert!(!allowed_img("http://i.discogs.com/x.jpg"));
        assert!(!allowed_img("https://evil.com/?discogs.com"));
        assert!(!allowed_img("https://discogs.com.evil.com/x"));
    }
}
