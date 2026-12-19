//! Vergelijkt een album uit de kast met wat Apple Music heeft. Alleen rekenwerk, geen netwerk of database.
//!
//! Een barcode of titel is niet genoeg: onder dezelfde barcode staat bij Apple soms een uitgebreide heruitgave met andere
//! nummers op dezelfde plek. Daarom telt per nummer de titel, en de speelduur als die bekend is.

use crate::{db::{Release, Track}, zoek::vouw};

#[derive(Clone, Debug, Default)]
pub struct Nummer {
    pub id: i64,
    pub album_id: i64,
    pub titel: String,
    pub artiest: String,
    pub seconden: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Album {
    pub id: i64,
    pub titel: String,
    pub artiest: String,
    pub jaar: String,
    pub aantal: i64,
    pub nummers: Vec<Nummer>,
}

/// Toevoegingen die niets zeggen over welke opname het is...
const BIJZAAK: [&str; 14] = ["remaster", "remastered", "remasters", "deluxe", "expanded", "anniversary", "edition", "reissue", "bonus", "feat",
    "ft", "featuring", "mono", "stereo"];
const BIJZAAK_HEEL: [&str; 6] = ["album version", "original version", "lp version", "explicit", "single", "ep"];
/// ...behalve als er ook een van deze woorden in staat: dan is het een andere opname.
const ANDERS: [&str; 14] = ["live", "remix", "mix", "demo", "acoustic", "instrumental", "edit", "karaoke", "reprise", "rehearsal", "take",
    "outtake", "radio", "dub"];

fn bijzaak(deel: &str) -> bool {
    let v = vouw(deel);
    BIJZAAK_HEEL.contains(&v.as_str())
        || (v.split(' ').any(|w| BIJZAAK.contains(&w)) && !v.split(' ').any(|w| ANDERS.contains(&w)))
}

/// Titel om te vergelijken: "Holiday (2024 Remaster)" wordt "holiday", "Holiday (Live)" blijft "holiday live".
pub fn kaal(titel: &str) -> String {
    let mut t = titel.to_string();
    let mut vanaf = 0;
    while let Some(a) = t[vanaf..].find(['(', '[']).map(|i| i + vanaf) {
        let sluit = if t[a..].starts_with('(') { ')' } else { ']' };
        let Some(b) = t[a..].find(sluit).map(|i| i + a) else { break };
        if a > 0 && bijzaak(&t[a + 1..b]) {
            t.replace_range(a..=b, " ");
        }
        vanaf = a + 1;
    }
    while let Some(i) = t.rfind(" - ").or_else(|| t.rfind(" – ")) {
        if !bijzaak(t[i..].trim_start_matches([' ', '-', '–'])) {
            break;
        }
        t.truncate(i);
    }
    let mut v = vouw(&t);
    if let Some(i) = [" feat ", " ft ", " featuring "].iter().filter_map(|w| v.find(w)).min() {
        v.truncate(i);
    }
    let v = v.split(' ').filter(|w| *w != "and").collect::<Vec<_>>().join(" ");
    if v.is_empty() { titel.trim().to_lowercase() } else { v }
}

pub fn verzamel(artiest: &str) -> bool {
    matches!(vouw(artiest).as_str(), "various" | "various artists" | "diverse artiesten" | "verschillende artiesten")
}

/// "Band & Gast" en "Band" zijn voor ons dezelfde; "The" telt niet mee.
pub fn zelfde_artiest(a: &str, b: &str) -> bool {
    if verzamel(a) || verzamel(b) {
        return verzamel(a) && verzamel(b);
    }
    let woorden = |s: &str| -> Vec<String> {
        let v = vouw(s);
        let w: Vec<String> = v.split(' ').filter(|w| !matches!(*w, "the" | "and" | "")).map(String::from).collect();
        if w.is_empty() { vec![s.trim().to_lowercase()] } else { w }
    };
    let (a, b) = (woorden(a), woorden(b));
    a.iter().all(|w| b.contains(w)) || b.iter().all(|w| a.contains(w))
}

/// "3:21" of "1:02:03" in seconden.
pub fn seconden(duur: &str) -> Option<i64> {
    let mut n = 0;
    for deel in duur.trim().split(':') {
        n = n * 60 + deel.parse::<u16>().ok()? as i64;
    }
    (n > 0).then_some(n)
}

fn afstand(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut rij: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut schuin = rij[0];
        rij[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let nieuw = (schuin + usize::from(x != *y)).min(rij[j] + 1).min(rij[j + 1] + 1);
            schuin = std::mem::replace(&mut rij[j + 1], nieuw);
        }
    }
    rij[b.len()]
}

/// Een tikfout verschil mag, maar "Deel 1" en "Deel 2" zijn nooit hetzelfde.
fn bijna(a: &str, b: &str) -> bool {
    let cijfers = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    cijfers(a) == cijfers(b) && afstand(a, b) <= a.chars().count().min(b.chars().count()) / 6
}

/// Zoekt bij elk eigen nummer het bijbehorende nummer uit de lijst; elk nummer wordt hooguit één keer gebruikt.
pub fn koppel(eigen: &[Track], apple: &[Nummer]) -> Vec<Option<usize>> {
    let a: Vec<String> = eigen.iter().map(|t| kaal(&t.title)).collect();
    let b: Vec<String> = apple.iter().map(|n| kaal(&n.titel)).collect();
    let dicht = |s: &str| s.replace(' ', "");
    let mut uit = vec![None; eigen.len()];
    let mut bezet = vec![false; apple.len()];
    // Eerst alles wat precies klopt, zodat een bijna gelijke titel nooit de plek van de juiste inneemt.
    for precies in [true, false] {
        for (i, t) in eigen.iter().enumerate() {
            if uit[i].is_some() {
                continue;
            }
            let duur = seconden(&t.duration);
            let beste = (0..apple.len())
                .filter(|&j| !bezet[j])
                .filter_map(|j| {
                    let verschil = duur.zip(apple[j].seconden).map(|(x, y)| (x - y).abs());
                    let goed = if precies {
                        dicht(&a[i]) == dicht(&b[j]) && verschil.is_none_or(|v| v <= 20)
                    } else {
                        verschil.is_some_and(|v| v <= 4) && bijna(&a[i], &b[j])
                    };
                    goed.then_some((verschil.unwrap_or(0), i.abs_diff(j), j))
                })
                .min();
            if let Some((_, _, j)) = beste {
                uit[i] = Some(j);
                bezet[j] = true;
            }
        }
    }
    uit
}

pub struct Oordeel {
    /// Zeker genoeg om zonder controle te gebruiken.
    pub zeker: bool,
    pub koppeling: Vec<Option<usize>>,
    /// Voor het kiezen tussen albums: hoger is beter.
    pub punten: i64,
}

/// Is dit het album? `None` als het er te weinig op lijkt om zelfs maar voor te stellen.
pub fn beoordeel(r: &Release, a: &Album, barcode: bool) -> Option<Oordeel> {
    let koppeling = koppel(&r.tracks, &a.nummers);
    let (n, totaal) = (koppeling.iter().flatten().count(), r.tracks.len());
    let artiest = zelfde_artiest(&r.artist, &a.artiest);
    let titel = kaal(&r.title) == kaal(&a.titel);
    let deel = |tiende: usize| totaal > 0 && n * 10 >= totaal * tiende;
    let zeker = if barcode { deel(5) } else { artiest && titel && deel(8) };
    let voorstel = zeker || (artiest && deel(5)) || (barcode && n > 0) || (artiest && titel && (n > 0 || totaal == 0));
    // Bij evenveel nummers wint het album met de juiste titel en de minste extra's.
    let punten = n as i64 * 1000 + if titel { 500 } else { 0 } - (a.nummers.len() - n).min(400) as i64;
    voorstel.then_some(Oordeel { zeker, koppeling, punten })
}

/// Een los gezocht nummer: zelfde titel en artiest, en dezelfde speelduur als die bekend is.
pub fn los(t: &Track, artiest: &str, apple: &[Nummer]) -> Option<usize> {
    let (titel, duur) = (kaal(&t.title), seconden(&t.duration));
    (0..apple.len())
        .filter(|&j| kaal(&apple[j].titel) == titel && zelfde_artiest(artiest, &apple[j].artiest))
        .filter_map(|j| {
            let v = duur.zip(apple[j].seconden).map_or(0, |(x, y)| (x - y).abs());
            (v <= 10).then_some((v, j))
        })
        .min()
        .map(|(_, j)| j)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, duration: &str) -> Track {
        Track { title: title.into(), duration: duration.into(), ..Default::default() }
    }
    fn n(titel: &str, seconden: i64) -> Nummer {
        Nummer { titel: titel.into(), seconden: Some(seconden), artiest: "Band".into(), ..Default::default() }
    }
    fn plaat(tracks: Vec<Track>) -> Release {
        Release { title: "Plaat".into(), artist: "Band".into(), tracks, ..Default::default() }
    }
    fn album(titel: &str, nummers: Vec<Nummer>) -> Album {
        Album { titel: titel.into(), artiest: "Band".into(), nummers, ..Default::default() }
    }

    #[test]
    fn titels() {
        for (a, b) in [
            ("My Name Is Jonas (2024 Remaster)", "my name is jonas"), ("Come Together - 2009 Remaster", "come together"), ("Song [Album Version]", "song"),
            ("Song (Live)", "song live"), ("Song (Live / 2010 Remaster)", "song live 2010 remaster"), ("Undone - The Sweater Song", "undone the sweater song"),
            ("Rock & Roll", "rock roll"), ("Rock and Roll", "rock roll"), ("Song (feat. Gast) [Remastered]", "song"), ("Song feat. Gast", "song"),
            ("Dookie (30th Anniversary Deluxe Edition)", "dookie"), ("Weezer (Green Album)", "weezer green album"), ("Africa - Single", "africa"),
            ("(Remastered)", "remastered"), ("Kapot (Remaster", "kapot remaster"), ("???", "???"), ("Été (Édition Remastered)", "ete"),
        ] {
            assert_eq!(kaal(a), b, "{a}");
        }
    }

    #[test]
    fn artiesten_en_duur() {
        assert!(zelfde_artiest("The Beatles", "Beatles") && zelfde_artiest("Band & Gast", "Band") && zelfde_artiest("The The", "the the"));
        assert!(zelfde_artiest("Various", "Verschillende artiesten") && !zelfde_artiest("Various", "Band") && !zelfde_artiest("Yes", "No"));
        assert_eq!(["3:21", "1:02:03", "", "x:1", "0:00"].map(seconden), [Some(201), Some(3723), None, None, None]);
    }

    #[test]
    fn nummers_koppelen() {
        let eigen = [t("Intro", "1:00"), t("Lied", "3:00"), t("Intro", "2:00"), t("Deel 1", "4:00"), t("Deel 2", "4:01"), t("Verkeerd gespeld nummer", "5:00"), t("Lang", "3:00")];
        let apple = [n("Intro", 121), n("Intro", 60), n("Lied (Live)", 180), n("Deel 2", 241), n("Verkeerd gespelt nummer", 301), n("Lang", 400), n("Lied (Remastered)", 183)];
        assert_eq!(koppel(&eigen, &apple), [Some(1), Some(6), Some(0), None, Some(3), Some(4), None]);
    }

    #[test]
    fn albums_beoordelen() {
        let r = plaat(vec![t("A", "3:00"), t("B", "3:00"), t("C", "")]);
        let goed = album("Plaat (Remastered)", vec![n("A", 181), n("B", 179), n("C", 200)]);
        let ruim = album("Plaat (Deluxe Edition)", vec![n("A", 181), n("B", 179), n("C", 200), n("D", 1), n("E", 1)]);
        let (g, d) = (beoordeel(&r, &goed, false).unwrap(), beoordeel(&r, &ruim, false).unwrap());
        assert!(g.zeker && d.zeker && g.punten > d.punten, "de gewone uitgave gaat voor");
        assert!(!beoordeel(&r, &album("Het beste van", goed.nummers.clone()), false).unwrap().zeker, "andere titel: eerst controleren");
        assert!(beoordeel(&r, &album("Plaat", vec![n("X", 180)]), false).is_none());
        assert!(beoordeel(&r, &album("Iets anders", vec![n("X", 180)]), true).is_none(), "een barcode alleen is niet genoeg");
        let mut vreemd = goed.clone();
        vreemd.artiest = "Coverband".into();
        assert!(beoordeel(&r, &vreemd, false).is_none());
        assert!(!beoordeel(&plaat(vec![]), &goed, false).unwrap().zeker, "zonder eigen nummers nooit zeker");
    }

    #[test]
    fn losse_nummers() {
        let apple = [n("Lied (Live)", 180), n("Lied", 250), n("Lied", 184), n("Lied", 181)];
        assert_eq!(los(&t("Lied", "3:00"), "Band", &apple), Some(3));
        assert_eq!(los(&t("Lied", "3:00"), "Ander", &apple), None);
        assert_eq!(los(&t("Lied", ""), "Band", &apple), Some(1));
    }
}
