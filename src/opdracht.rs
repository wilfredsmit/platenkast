//! De opdracht `platenkast wachtwoord`: een nieuw wachtwoord instellen vanaf de server.

use crate::{login, migratie};
use rusqlite::{Connection, OpenFlags};
use std::{
    io::{stdin, stdout, IsTerminal, Write},
    path::Path,
    process::{Command, Stdio},
};

/// Andere eigenaar dan de database? Dan zouden er bestanden ontstaan waar de service niet bij kan.
#[cfg(target_os = "linux")]
fn juiste_gebruiker(db: &Path) -> bool {
    use std::os::linux::fs::MetadataExt;
    let uid = |p: &Path| std::fs::metadata(p).map(|m| m.st_uid()).ok();
    uid(db) == uid(Path::new("/proc/self"))
}
#[cfg(not(target_os = "linux"))]
fn juiste_gebruiker(_: &Path) -> bool {
    true
}

fn vraag(tekst: &str) -> Result<String, String> {
    let scherm = stdin().is_terminal();
    let echo = |aan: &str| {
        if scherm {
            let _ = Command::new("stty").arg(aan).stdin(Stdio::inherit()).status();
        }
    };
    if scherm {
        print!("{tekst}: ");
        stdout().flush().map_err(|e| e.to_string())?;
    }
    echo("-echo");
    let mut regel = String::new();
    let gelezen = stdin().read_line(&mut regel);
    echo("echo");
    if scherm {
        println!();
    }
    gelezen.map_err(|e| format!("lezen mislukt: {e}"))?;
    Ok(regel.trim_end_matches(['\r', '\n']).to_string())
}

pub fn wachtwoord(data: &Path) -> Result<(), String> {
    let db = data.join("platenkast.db");
    if !db.exists() {
        return Err(format!("geen database gevonden op {}; klopt DATA_DIR?", db.display()));
    }
    if !juiste_gebruiker(&db) {
        return Err(format!(
            "voer dit uit als de eigenaar van de database:\n  runuser -u platenkast -- env DATA_DIR={} platenkast wachtwoord",
            data.display()
        ));
    }
    let c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| format!("database openen mislukt: {e}"))?;
    if !migratie::is_actueel(&c).map_err(|e| e.to_string())? {
        return Err("de database hoort bij een andere versie; start eerst de service van deze versie".into());
    }
    let nieuw = vraag(&format!("Nieuw wachtwoord (minstens {} tekens)", login::MIN_TEKENS))?;
    if stdin().is_terminal() && vraag("Nog een keer")? != nieuw {
        return Err("de wachtwoorden zijn niet gelijk; er is niets gewijzigd".into());
    }
    login::stel_in(&c, &nieuw)?;
    println!("Het wachtwoord is ingesteld. Alle apparaten zijn uitgelogd.");
    Ok(())
}
