# Platenkast

Metadata van je CD's, LP's en MP3-uitgaven, opgehaald van Discogs. Eén Rust-binary (axum + SQLite)
met een ingebouwde, responsieve webfrontend. Geen muziekbestanden, alleen metadata en hoezen.

## Installeren op Proxmox

1. Maak een Discogs-token: discogs.com → Settings → Developers → *Generate new token*.
2. Op de Proxmox-host, in de map met `platenkast.tar.gz` en dit project uitgepakt:

       DISCOGS_TOKEN=jouw_token ./deploy/create-lxc.sh ./platenkast.tar.gz

   Dit maakt een Debian 13-LXC, bouwt de app daarin en start hem als systemd-service op poort 8080.
   Variabelen zoals `CTID`, `STORAGE`, `BRIDGE`, `MEMORY` zijn overschrijfbaar (zie bovenin het script).
3. Bestaande Debian 13-container? Pak het project uit en draai `./deploy/install.sh` als root.
   Opnieuw draaien = updaten.

Het token staat in `/etc/platenkast.env`; na wijzigen: `systemctl restart platenkast`.
Data (database + hoezen) staat in `/var/lib/platenkast`.

## Wachtwoord

Bij het eerste bezoek kies je een wachtwoord. Doe dat direct na de installatie of de update naar 0.9.0: wie de app als
eerste opent, kiest het. Daarna blijft elk apparaat ingelogd tot 90 dagen na het laatste bezoek. Wijzigen en uitloggen
gaat via *Beveiliging*, onderaan elke pagina.

Vergeten? Stel in de container een nieuw wachtwoord in. Je collectie blijft staan en alle apparaten worden uitgelogd:

    runuser -u platenkast -- env DATA_DIR=/var/lib/platenkast platenkast wachtwoord

Log bij voorkeur in via HTTPS; over gewoon `http://` gaat het wachtwoord onversleuteld over je netwerk. Laat je reverse
proxy de header `X-Forwarded-Proto` meesturen (in nginx: `proxy_set_header X-Forwarded-Proto $scheme;`), dan is de
cookie alleen via HTTPS te gebruiken. Laat de proxy de hoezen niet zelf bewaren (in Nginx Proxy Manager: *Cache Assets*
uit), anders kan die ze ook zonder login tonen.

## Back-up

Elke nacht na 03:00 maakt Platenkast zelf een volledige export in `/var/lib/platenkast/backups`, maar alleen als er iets
is gewijzigd. De laatste vijf blijven bewaard; een gemiste nacht wordt ingehaald zodra de app weer draait. Je vindt en
downloadt ze onder *Export en import*; terugzetten gaat via *Importeren*.

Deze back-ups staan op dezelfde schijf als de collectie. Neem de container daarom ook mee in de back-up van Proxmox,
of laat `BACKUP_DIR` naar een andere schijf wijzen. Die map moet schrijfbaar zijn voor de gebruiker `platenkast` en in
`ReadWritePaths` van de systemd-service staan.

Kopieer `/var/lib/platenkast` niet terwijl de app draait: de database kan dan onvolledig zijn. Stop eerst de service.

## Databasemigraties

Bij het starten werkt Platenkast de structuur van de database zo nodig zelf bij. Vooraf komt er een kopie in de map met
back-ups, zoals `platenkast-voor-migratie-0-naar-1.db`. Lukt die kopie of de migratie niet, dan blijft de database zoals
hij was en start de app niet; de reden staat in het logboek. Deze kopieën worden niet automatisch opgeruimd.

Een oudere Platenkast weigert te starten met een database die door een nieuwere versie is bijgewerkt. (Versie 0.7.1 en
ouder controleren dit nog niet.) Zo zet je de kopie terug; wat je na de migratie
hebt toegevoegd of gewijzigd, raak je daarmee kwijt:

    systemctl stop platenkast
    cd /var/lib/platenkast
    mkdir -p oud && mv platenkast.db* oud/
    install -o platenkast -g platenkast -m 0644 backups/platenkast-voor-migratie-X-naar-Y.db platenkast.db

Installeer daarna de oudere versie en start de service.

## Status en storingen

`GET /api/health` geeft 200 als de app en de database werken en 503 bij een storing. Onderaan elke pagina verschijnt
dan ook een melding. Een storing bij Discogs telt niet mee. Bij een interne fout toont de app een foutnummer; de
oorzaak vind je daarmee terug in het logboek:

    journalctl -u platenkast | grep <foutnummer>

## Camera en HTTPS

Browsers geven alleen toegang tot de camera via HTTPS (of localhost). Over gewoon `http://` op je telefoon
werkt "Foto van barcode" wel (die opent de camera-app van het toestel), maar "Scan met camera" niet.
Zet voor live scannen een reverse proxy met TLS voor de app (bijv. Nginx Proxy Manager of Caddy).

## Export en import

Via *Export en import*, onderaan elke pagina. De export is één zip met `collectie.json` (alle velden, notities en
tracklists) en de map `hoezen/`. Je kiest zelf welke media meegaan.

Bij importeren zie je eerst wat er in het bestand staat; pas na bevestigen wordt er opgeslagen. Albums die
je al hebt (zelfde Discogs-nummer) worden overgeslagen, tenzij je *Bestaande albums overschrijven* aanvinkt.
Gaat er iets mis, dan blijft de collectie ongewijzigd. Importeren werkt zonder Discogs-token.

Maximaal 4 GB per bestand. Draai je achter nginx, zet dan `client_max_body_size` hoog genoeg. Tijdelijke
bestanden staan in `DATA_DIR/tmp`; houd daar ruimte vrij ter grootte van de export.

## Configuratie (omgevingsvariabelen)

| Variabele | Standaard | Betekenis |
|---|---|---|
| `DISCOGS_TOKEN` | – | verplicht voor zoeken/toevoegen |
| `BIND` | `0.0.0.0:8080` | luisteradres |
| `DATA_DIR` | `./data` | database en hoezen |
| `BACKUP_KEEP` | `5` | aantal automatische back-ups; `0` zet ze uit |
| `BACKUP_DIR` | `DATA_DIR/backups` | map voor automatische back-ups |
| `DISCOGS_API_URL` | `https://api.discogs.com` | alleen voor tests |

## Beveiliging

Alles behalve het inlogscherm en de health-check vraagt om een login. Het wachtwoord staat alleen als hash (Argon2id) in
de database en zit niet in een export. Na vijf foute pogingen loopt de wachttijd op tot een minuut.

De app stuurt zelf beveiligingskoppen mee, waaronder een Content-Security-Policy: scripts en stijl komen alleen van de
eigen server en de app is niet in een andere pagina in te sluiten. Zet HSTS zo nodig in je reverse proxy.

## Ontwikkelen

    cargo run          # DISCOGS_TOKEN=... DATA_DIR=./data
    cargo test

Rust 1.97 of nieuwer is nodig. `rust-toolchain.toml` legt de versie vast waarmee wordt gebouwd: rustup en de
installatiescripts halen die zelf op. Debian 13 heeft alleen Rust 1.85, dus het pakket `cargo` is niet genoeg.
Voor een nieuwe Rust-versie pas je `rust-toolchain.toml` en `rust-version` in `Cargo.toml` aan; `Cargo.lock` hoort bij het project.
Een wijziging in de database is altijd een nieuw bestand in `database/migrations/`, aangemeld in `src/migratie.rs`.
Pas een uitgebrachte migratie nooit meer aan.
Onderaan elke pagina kies je tussen *Automatisch* (volgt je apparaat), *Licht* en *Donker*; de keuze geldt per browser.
Het versienummer onderaan elke pagina komt bij het bouwen uit `version` in `Cargo.toml`.
Het lettertype Familjen Grotesk is ingebouwd (SIL Open Font License, zie `static/fonts/OFL.txt`).

## API

Zie [docs/API.md](docs/API.md). De volledige OpenAPI-beschrijving staat na het inloggen op `/api/v1/openapi.json`.
