# Platenkast

[![Controle](https://github.com/wilfredsmit/platenkast/actions/workflows/controle.yml/badge.svg)](https://github.com/wilfredsmit/platenkast/actions/workflows/controle.yml)

Metadata van je CD's, LP's en MP3-uitgaven, opgehaald van Discogs. Eén Rust-binary (axum + SQLite)
met een ingebouwde, responsieve webfrontend. Geen muziekbestanden, alleen metadata en hoezen.

![Startpagina met een uitgelichte plaat, in de kleur van de hoes](docs/schermen/start.jpg)

| Hoezen | Ruggen |
|---|---|
| ![De collectie als hoezen](docs/schermen/hoezen.jpg) | ![De collectie als ruggen op een plank](docs/schermen/ruggen.jpg) |

De albums, artiesten en hoezen op de schermafbeeldingen zijn verzonnen.

## Installeren

Op de Proxmox-host, als root:

    bash -c "$(curl -fsSL https://raw.githubusercontent.com/wilfredsmit/community-scripts/main/ct/platenkast.sh)"

Dit maakt een LXC met Debian 13 en installeert de nieuwste versie. Open daarna `http://<ip-adres>:8080` en kies meteen
een wachtwoord. Voor zoeken en toevoegen is een gratis Discogs-token nodig.

## Documentatie

| | |
|---|---|
| [Installeren en beheren](docs/INSTALL.md) | LXC en VM, HTTPS, bijwerken, terug naar een vorige versie, back-ups, verwijderen, problemen oplossen |
| [Instellingen](docs/CONFIGURATION.md) | alles wat in `/etc/platenkast.env` kan |
| [API](docs/API.md) | adressen en afspraken |
| [Ontwerpkeuzes](docs/ONTWERP.md) | waarom de app zo in elkaar zit |

## Toevoegen

Scan de barcode met de camera van je telefoon, maak er een foto van, of zoek op catalogusnummer of naam. Titel, label,
tracklist en hoes komen van Discogs. Live scannen werkt alleen via HTTPS.

<img src="docs/schermen/telefoon.jpg" alt="Toevoegen op een telefoon, met scannen via de camera" width="260">

## Afspelen met Apple Music

Platenkast zoekt bij elk album en elk nummer vanzelf de bijbehorende uitgave op Apple Music. Op de albumpagina speel je
een nummer of het hele album af in de speler van Apple, die blijft staan terwijl je verder bladert. Die speler laat van
elk nummer een fragment van anderhalve minuut horen. Het hele nummer luister je via *Open in Apple Music*, in de app of op
de site van Apple.

![Albumpagina met afspeelknoppen en je eigen notities](docs/schermen/album.jpg)

In het menu staat onder *Apple Music* hoe ver het opzoeken is, en welke albums je zelf kunt nakijken. Het land stel je in
met `APPLE_LAND`, zie [Instellingen](docs/CONFIGURATION.md).

## Artiesten

Klik op de naam van een artiest voor een pagina met al zijn albums in je collectie en, als die er is, een korte tekst uit
Wikipedia (Nederlands, anders Engels). Platenkast zoekt die teksten op de achtergrond op via Wikidata. Wil je dat niet,
zet dan `ARTIEST_INFO=uit`, zie [Instellingen](docs/CONFIGURATION.md).

![Artiestpagina met een tekst uit Wikipedia en de albums in je collectie](docs/schermen/artiest.jpg)

## Export en import

Via *Export en import*, in het menu rechtsboven (op een telefoon onderaan elke pagina).
De export is één zip met `collectie.json` (alle velden, notities en tracklists) en de map `hoezen/`. Je kiest zelf welke media meegaan.

Bij importeren zie je eerst wat er in het bestand staat; pas na bevestigen wordt er opgeslagen. Albums die
je al hebt (zelfde Discogs-nummer) worden overgeslagen, tenzij je *Bestaande albums overschrijven* aanvinkt.
Bevestig je niet binnen een uur, dan wordt het geüploade bestand weggegooid.
Gaat er iets mis, dan blijft de collectie ongewijzigd. Importeren werkt zonder Discogs-token.

Maximaal 4 GB per bestand. Draai je achter nginx, zet dan `client_max_body_size` hoog genoeg. Tijdelijke
bestanden staan in `DATA_DIR/tmp`; houd daar ruimte vrij ter grootte van de export.

## Beveiliging

Alles behalve het inlogscherm en de health-check vraagt om een login. Het wachtwoord staat alleen als hash (Argon2id) in
de database en zit niet in een export. Na vijf foute pogingen loopt de wachttijd op tot een minuut.

De app stuurt zelf beveiligingskoppen mee, waaronder een Content-Security-Policy: scripts en stijl komen alleen van de
eigen server, alleen de speler van Apple Music staat in een afgeschermd kader, en de app is niet in een andere pagina in te sluiten. Zet HSTS zo nodig in je reverse proxy.

## Ontwikkelen

    cargo run          # DISCOGS_TOKEN=... DATA_DIR=./data
    cargo test

De frontend wordt getest in een echte browser, met een nagemaakte Discogs (Node.js 20.15 of nieuwer nodig):

    ./frontend-tests/draai.sh            # of: draai.sh webkit, de motor van Safari

GitHub doet dit allemaal bij elke push en zoekt elke week naar bekende beveiligingsproblemen in de gebruikte
bibliotheken. Wacht met een release tot *Controle* groen is.

Rust 1.97 of nieuwer is nodig. `rust-toolchain.toml` legt de versie vast waarmee wordt gebouwd: rustup en de
installatiescripts halen die zelf op. Debian 13 heeft alleen Rust 1.85, dus het pakket `cargo` is niet genoeg.
Voor een nieuwe Rust-versie pas je `rust-toolchain.toml` en `rust-version` in `Cargo.toml` aan; `Cargo.lock` hoort bij het project.
Een wijziging in de database is altijd een nieuw bestand in `database/migrations/`, aangemeld in `src/migratie.rs`.
Pas een uitgebrachte migratie nooit meer aan.
Onderaan elke pagina kies je tussen *Automatisch* (volgt je apparaat), *Licht* en *Donker*; de keuze geldt per browser.
Het versienummer onderaan elke pagina komt bij het bouwen uit `version` in `Cargo.toml`.
Het lettertype Familjen Grotesk is ingebouwd (SIL Open Font License, zie `static/fonts/OFL.txt`).
Het logo staat in `static/logo/`: `logo.webp` voor de pagina, `beginscherm.png` voor telefoons en `tabblad.png` voor het browsertabblad.

## Licentie

GPL-3.0, zie [LICENSE](LICENSE).
