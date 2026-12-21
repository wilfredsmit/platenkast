//! Samenvattingen uit Wikipedia over artiesten, in het Nederlands en anders in het Engels.
//!
//! Wikidata wijst bij een Discogs-nummer (eigenschap P1953) het juiste artikel aan; zoeken op naam zou bij artiesten met
//! dezelfde naam het verkeerde artikel geven. De tekst staat onder CC BY-SA 4.0 en wordt daarom altijd met bron getoond.

use crate::{AppError, Res};
use reqwest::Url;
use serde::Serialize;
use serde_json::Value;
use std::{env, time::Duration};

/// Talen in volgorde van voorkeur.
const TALEN: [&str; 2] = ["nl", "en"];
const WIKIDATA: &str = "https://www.wikidata.org";
/// `{taal}` wordt de taalcode.
const WIKIPEDIA: &str = "https://{taal}.wikipedia.org";
const MAX_TEKST: usize = 3000;

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct Wikipedia {
    /// `nl` of `en`.
    pub taal: String,
    pub titel: String,
    /// Gewone tekst, geen HTML.
    pub tekst: String,
    pub url: String,
}

impl Wikipedia {
    /// De link wordt gemaakt, niet bewaard: zo komt er nooit een vreemde link op de pagina.
    pub fn nieuw(taal: String, titel: String, tekst: String) -> Self {
        let taal = if TALEN.contains(&taal.as_str()) { taal } else { "en".into() };
        let mut url = Url::parse(&format!("https://{taal}.wikipedia.org/wiki/")).expect("vast adres");
        url.path_segments_mut().expect("vast adres").pop_if_empty().push(&titel.replace(' ', "_"));
        Self { url: url.into(), taal, titel, tekst }
    }
}

pub struct Wiki {
    /// `None`: uitgeschakeld met `ARTIEST_INFO=uit`.
    http: Option<reqwest::Client>,
    wikidata: String,
    wikipedia: String,
    /// Wekt de achtergrondtaak als er albums bij komen, zodat een nieuwe artiest niet hoeft te wachten.
    wekker: tokio::sync::Notify,
}

/// De oorzaak gaat naar het logboek, de gebruiker krijgt een leesbare melding.
fn mislukt(oorzaak: reqwest::Error) -> AppError {
    tracing::warn!("Wikipedia: {oorzaak:?}");
    AppError::new(502, "Wikipedia is niet bereikbaar")
}

impl Wiki {
    pub fn uit_omgeving() -> Self {
        let aan = !env::var("ARTIEST_INFO").is_ok_and(|w| w.trim().eq_ignore_ascii_case("uit"));
        Self::nieuw(
            aan,
            env::var("WIKIDATA_API_URL").unwrap_or_else(|_| WIKIDATA.into()),
            env::var("WIKIPEDIA_API_URL").unwrap_or_else(|_| WIKIPEDIA.into()),
        )
    }

    pub fn nieuw(aan: bool, wikidata: String, wikipedia: String) -> Self {
        // Wikimedia wil weten wie er vraagt, met een adres om contact op te nemen.
        let http = aan.then(|| {
            reqwest::Client::builder()
                .user_agent(concat!("Platenkast/", env!("CARGO_PKG_VERSION"), " (https://github.com/wilfredsmit/platenkast)"))
                .timeout(Duration::from_secs(25))
                .build()
                .expect("HTTP-client")
        });
        Self { http, wikidata, wikipedia, wekker: Default::default() }
    }

    /// Er zijn albums bij gekomen.
    pub fn wek(&self) {
        self.wekker.notify_one();
    }

    pub async fn gewekt(&self) {
        self.wekker.notified().await;
    }

    pub fn aan(&self) -> bool {
        self.http.is_some()
    }

    /// Het antwoord als JSON; `None` bij 404.
    async fn vraag(&self, url: Url) -> Res<Option<Value>> {
        let http = self.http.as_ref().ok_or_else(|| AppError::new(503, "Artiestinformatie staat uit op de server"))?;
        let resp = http.get(url).send().await.map_err(mislukt)?;
        match resp.status().as_u16() {
            200..=299 => Ok(Some(resp.json().await.map_err(mislukt)?)),
            404 => Ok(None),
            429 => Err(AppError::new(429, "Wikipedia vraagt om het rustiger aan te doen")),
            c => Err(AppError::new(502, format!("Wikipedia gaf status {c}"))),
        }
    }

    fn wikidata(&self, params: &[(&str, &str)]) -> Res<Url> {
        Url::parse_with_params(&format!("{}/w/api.php", self.wikidata), params.iter().chain(&[("format", "json")]))
            .map_err(|_| AppError::new(500, "WIKIDATA_API_URL is geen geldig adres"))
    }

    /// Het artikel bij een Discogs-artiest; `None` als er geen is. Een storing is een fout, nooit "geen artikel".
    pub async fn zoek(&self, discogs_id: i64) -> Res<Option<Wikipedia>> {
        let zoek = format!("haswbstatement:P1953={discogs_id}");
        let v = self.vraag(self.wikidata(&[("action", "query"), ("list", "search"), ("srsearch", &zoek), ("srlimit", "1"), ("srprop", "")])?).await?;
        let Some(item) = v.as_ref().and_then(|v| v["query"]["search"][0]["title"].as_str()).filter(|q| is_item(q)).map(String::from) else {
            return Ok(None);
        };
        let sites = TALEN.map(|t| format!("{t}wiki")).join("|");
        let v = self.vraag(self.wikidata(&[("action", "wbgetentities"), ("ids", &item), ("props", "sitelinks"), ("sitefilter", &sites)])?).await?;
        let Some(v) = v else { return Ok(None) };
        for taal in TALEN {
            let Some(titel) = v["entities"][&item]["sitelinks"][format!("{taal}wiki")]["title"].as_str() else { continue };
            let mut url = Url::parse(&format!("{}/api/rest_v1/page/summary/", self.wikipedia.replace("{taal}", taal)))
                .map_err(|_| AppError::new(500, "WIKIPEDIA_API_URL is geen geldig adres"))?;
            url.path_segments_mut().map_err(|_| AppError::new(500, "WIKIPEDIA_API_URL is geen geldig adres"))?.pop_if_empty().push(titel);
            let Some(s) = self.vraag(url).await? else { continue };
            // Alleen een gewoon artikel over dit item; geen doorverwijspagina.
            let tekst = s["extract"].as_str().unwrap_or("").trim();
            if s["type"] == "standard" && s["wikibase_item"] == item.as_str() && !tekst.is_empty() {
                return Ok(Some(Wikipedia::nieuw(taal.into(), titel.into(), kort(tekst))));
            }
        }
        Ok(None)
    }
}

fn is_item(q: &str) -> bool {
    q.len() > 1 && q.starts_with('Q') && q[1..].bytes().all(|b| b.is_ascii_digit())
}

/// Hooguit `MAX_TEKST` tekens, afgebroken na een hele zin.
fn kort(t: &str) -> String {
    if t.chars().count() <= MAX_TEKST {
        return t.into();
    }
    let deel: String = t.chars().take(MAX_TEKST).collect();
    match deel.rfind(". ") {
        Some(i) => deel[..=i].into(),
        None => format!("{deel}…"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_en_tekst() {
        let w = Wikipedia::nieuw("nl".into(), "AC/DC (band)".into(), String::new());
        assert_eq!(w.url, "https://nl.wikipedia.org/wiki/AC%2FDC_(band)");
        assert_eq!(Wikipedia::nieuw("evil.com/".into(), "x".into(), String::new()).url, "https://en.wikipedia.org/wiki/x");
        assert!(is_item("Q42") && !is_item("Q") && !is_item("P42") && !is_item("Q4 2"));
        let lang = "Een zin. ".repeat(500);
        assert!(kort(&lang).ends_with("zin.") && kort(&lang).chars().count() <= MAX_TEKST);
        assert_eq!(kort("kort"), "kort");
    }
}
