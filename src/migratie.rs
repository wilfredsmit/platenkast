//! Databasemigraties: genummerde SQL-bestanden die elk precies één keer worden uitgevoerd.
//!
//! SQLite onthoudt in `user_version` tot welk nummer de structuur is bijgewerkt. Een uitgebrachte
//! migratie wijzig je nooit meer; voeg voor een aanpassing een nieuw bestand toe aan `MIGRATIES`.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{fs, path::Path};

const MIGRATIES: &[&str] =
    &[include_str!("../database/migrations/0001_basis.sql"), include_str!("../database/migrations/0002_login.sql"),
      include_str!("../database/migrations/0003_apple.sql"), include_str!("../database/migrations/0004_artiesten.sql")];

pub fn versie(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("PRAGMA user_version", [], |r| r.get(0))
}

pub fn is_actueel(c: &Connection) -> rusqlite::Result<bool> {
    Ok(versie(c)? == MIGRATIES.len() as i64)
}

/// Werkt de structuur bij tot de nieuwste versie. Bij een fout blijft de database zoals hij was.
pub fn migreer(c: &Connection, kopieen: Option<&Path>) -> Result<(), String> {
    migreer_met(c, kopieen, MIGRATIES)
}

fn migreer_met(c: &Connection, kopieen: Option<&Path>, migraties: &[&str]) -> Result<(), String> {
    let sql = |e: rusqlite::Error| format!("databaseversie bepalen mislukt: {e}");
    let van = versie(c).map_err(sql)?;
    let naar = migraties.len() as i64;
    if van > naar {
        return Err(format!(
            "de database heeft versie {van}, maar deze Platenkast kent alleen versie {naar} en ouder. \
             Installeer een nieuwere Platenkast, of zet de kopie terug die vóór de migratie is gemaakt"
        ));
    }
    if van < naar {
        let leeg: bool = c.query_row("SELECT COUNT(*) = 0 FROM sqlite_master", [], |r| r.get(0)).map_err(sql)?;
        if let Some(dir) = kopieen.filter(|_| !leeg) {
            kopieer(c, dir, van, naar).map_err(|e| format!("kopie vóór de databasemigratie mislukt, er is niets gewijzigd: {e}"))?;
        }
        // Binnen een transactie is dit niet te wijzigen; een migratie die een tabel vervangt heeft het uit nodig.
        c.pragma_update(None, "foreign_keys", false).map_err(sql)?;
        for (nummer, stap) in (1..).zip(migraties).skip(van as usize) {
            voer_uit(c, nummer, stap).map_err(|e| format!("databasemigratie {nummer} mislukt en teruggedraaid: {e}"))?;
            tracing::info!("database bijgewerkt naar versie {nummer}");
        }
    }
    c.pragma_update(None, "foreign_keys", true).map_err(sql)
}

fn voer_uit(c: &Connection, nummer: i64, stap: &str) -> Result<(), String> {
    let uit = || -> rusqlite::Result<Option<String>> {
        let tx = Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
        tx.execute_batch(stap)?;
        let los = tx.query_row("PRAGMA foreign_key_check", [], |r| r.get(0)).optional()?;
        if los.is_none() {
            tx.pragma_update(None, "user_version", nummer)?;
            tx.commit()?;
        }
        Ok(los)
    };
    match uit() {
        Ok(None) => Ok(()),
        Ok(Some(tabel)) => Err(format!("rijen in {tabel} verwijzen naar iets dat niet bestaat")),
        Err(e) => Err(e.to_string()),
    }
}

/// Maakt een volledige kopie, ook van wat nog in de WAL staat. Pas als die compleet is krijgt hij zijn naam.
fn kopieer(c: &Connection, dir: &Path, van: i64, naar: i64) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dir)?;
    let naam = format!("platenkast-voor-migratie-{van}-naar-{naar}.db");
    let bezig = dir.join(format!(".bezig-{naam}"));
    if bezig.exists() {
        fs::remove_file(&bezig)?;
    }
    c.execute("VACUUM INTO ?1", [bezig.to_str().ok_or("de map heeft een onleesbare naam")?])?;
    fs::File::open(&bezig)?.sync_all()?;
    fs::rename(&bezig, dir.join(&naam))?;
    tracing::info!("kopie van de database gemaakt: {}", dir.join(&naam).display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Een database zoals 0.7.1 die achterlaat: wel tabellen, geen versienummer.
    fn oud(p: &Path) -> Connection {
        let c = Connection::open(p).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
        c.execute_batch(MIGRATIES[0]).unwrap();
        c.execute_batch("INSERT INTO releases (id, title) VALUES (1, 'Een'); INSERT INTO tracks (release_id, title) VALUES (1, 'Nummer');").unwrap();
        c
    }
    fn structuur(c: &Connection) -> Vec<String> {
        let mut st = c.prepare("SELECT name || COALESCE(sql, '') FROM sqlite_master ORDER BY name").unwrap();
        let v = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        v
    }
    fn aantal(c: &Connection) -> i64 {
        c.query_row("SELECT COUNT(*) FROM releases JOIN tracks ON release_id = releases.id", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn lege_database_krijgt_geen_kopie() {
        let d = tempfile::tempdir().unwrap();
        let c = Connection::open(d.path().join("nieuw.db")).unwrap();
        let kopieen = d.path().join("backups");
        migreer(&c, Some(&kopieen)).unwrap();
        assert_eq!(versie(&c).unwrap(), MIGRATIES.len() as i64);
        assert!(!kopieen.exists());
        let fk: bool = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert!(fk);
    }

    #[test]
    fn bestaande_collectie_blijft_gelijk() {
        let d = tempfile::tempdir().unwrap();
        let c = oud(&d.path().join("oud.db"));
        let voor = structuur(&c);
        migreer_met(&c, Some(d.path()), &MIGRATIES[..1]).unwrap();
        assert_eq!((structuur(&c), versie(&c).unwrap(), aantal(&c)), (voor, 1, 1));
        let kopie = d.path().join("platenkast-voor-migratie-0-naar-1.db");
        let k = Connection::open(&kopie).unwrap();
        assert_eq!((versie(&k).unwrap(), aantal(&k)), (0, 1));
        // Een tweede start doet niets meer.
        fs::remove_file(&kopie).unwrap();
        migreer_met(&c, Some(d.path()), &MIGRATIES[..1]).unwrap();
        assert!(!kopie.exists());
    }

    #[test]
    fn mislukte_migratie_verandert_niets() {
        let d = tempfile::tempdir().unwrap();
        let c = oud(&d.path().join("oud.db"));
        migreer_met(&c, None, &MIGRATIES[..1]).unwrap();
        let voor = structuur(&c);
        for stuk in ["ALTER TABLE releases ADD COLUMN plek TEXT; ONZIN;", "ALTER TABLE releases ADD COLUMN plek TEXT; DELETE FROM releases;"] {
            assert!(migreer_met(&c, None, &[MIGRATIES[0], stuk]).unwrap_err().contains("migratie 2 mislukt"));
            assert_eq!((structuur(&c), versie(&c).unwrap(), aantal(&c)), (voor.clone(), 1, 1));
        }
        migreer_met(&c, None, &[MIGRATIES[0], "ALTER TABLE releases ADD COLUMN plek TEXT;"]).unwrap();
        assert_eq!(versie(&c).unwrap(), 2);
    }

    #[test]
    fn zonder_kopie_geen_migratie() {
        let d = tempfile::tempdir().unwrap();
        let c = oud(&d.path().join("oud.db"));
        let geen_map = d.path().join("bestand");
        fs::write(&geen_map, "x").unwrap();
        assert!(migreer(&c, Some(&geen_map)).unwrap_err().contains("niets gewijzigd"));
        assert_eq!(versie(&c).unwrap(), 0);
    }

    #[test]
    fn te_nieuwe_database_wordt_geweigerd() {
        let c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "user_version", 99).unwrap();
        assert!(migreer(&c, None).unwrap_err().contains("versie 99"));
        assert!(structuur(&c).is_empty());
    }
}
