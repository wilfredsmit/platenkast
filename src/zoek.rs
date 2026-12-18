//! Zoeken zonder struikelblokken: hoofdletters, accenten en leestekens tellen niet mee.

use rusqlite::{functions::FunctionFlags, Connection};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// "Björk" wordt "bjork", "AC/DC" wordt "ac dc", "R.E.M." wordt "rem".
pub fn vouw(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        match c {
            'ø' => out.push('o'),
            'đ' | 'ð' => out.push('d'),
            'ł' => out.push('l'),
            'ı' => out.push('i'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ß' => out.push_str("ss"),
            'þ' => out.push_str("th"),
            '.' | '\'' | '’' | '‘' | '`' => {}
            c if c.is_alphanumeric() => out.push(c),
            _ if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// Alleen letters en cijfers: zo maakt "5 099902 988023" niet uit ten opzichte van "5099902988023".
fn code(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Elk woord uit de zoekopdracht moet ergens in de tekst of in een van de codes staan.
fn past(q: &str, tekst: &str, catno: &str, barcode: &str) -> bool {
    let q_schoon = vouw(q);
    if q_schoon.is_empty() {
        // Alleen leestekens, zoals de band "!!!".
        return tekst.contains(q.trim());
    }
    let (tekst, catno, barcode) = (vouw(tekst), code(catno), code(barcode));
    q_schoon.split(' ').all(|w| {
        // Een scanner geeft een UPC soms met een extra nul ervoor (EAN-13).
        let kort = if w.len() == 13 && w.bytes().all(|b| b.is_ascii_digit()) { w.strip_prefix('0') } else { None };
        tekst.contains(w) || catno.contains(w) || barcode.contains(kort.unwrap_or(w))
    })
}

/// Maakt `past(zoekopdracht, tekst, catalogusnummer, barcode)` beschikbaar in SQL.
pub fn registreer(c: &Connection) -> rusqlite::Result<()> {
    c.create_scalar_function(
        "past",
        4,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |x| {
            let t = |i| x.get_raw(i).as_str().unwrap_or("");
            Ok(past(t(0), t(1), t(2), t(3)))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vouwen() {
        for (a, b) in [
            ("BJÖRK", "bjork"), ("Bjo\u{308}rk", "bjork"), ("AC/DC", "ac dc"), ("R.E.M.", "rem"), ("Don’t  Stop!", "dont stop"),
            ("Sigur Rós – Ágætis", "sigur ros agaetis"), ("Mø", "mo"), ("İ", "i"), ("!!!", ""),
        ] {
            assert_eq!(vouw(a), b);
        }
    }

    #[test]
    fn woorden_en_codes() {
        let t = "The Beatles Abbey Road 1969 Rock";
        assert!(past("beatles abbey road", t, "", ""));
        assert!(past("1969 beatles", t, "", ""));
        assert!(!past("beatles help", t, "", ""));
        assert!(!past("%", t, "", "") && !past("_", t, "", ""));
        assert!(past("5016958046620", "", "", "5 016958 046620"));
        assert!(past("5 016958 046620", "", "", "5016958046620"));
        assert!(past("0075992739528", "", "", "0 7599-27395-2 8"));
        assert!(past("0075992739528", "", "", "075992739528"));
        assert!(past("shvl804", "", "SHVL 804", ""));
        assert!(past("SHVL 804", "", "SHVL804", ""));
        assert!(past("!!!", "!!! Louden Up Now", "", ""));
    }
}
