# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Platenkast beheert de metadata en hoezen van een collectie cd's, lp's en digitale albums: één Rust-binary (axum + SQLite)
met ingebouwde webfrontend, voor één eigenaar. Alles is in het Nederlands: namen in de code, commentaar, meldingen,
documentatie en commits. Houd dat zo.

## Commando's

    DISCOGS_TOKEN=... DATA_DIR=./data cargo run        # http://localhost:8080; werkt ook zonder token
    cargo test --locked
    cargo test --locked apple_twijfel_bevestigen       # één test, op (deel van de) naam
    cargo clippy --locked --all-targets -- -D warnings

Frontendtests (Playwright, Node.js 20.15+):

    ./frontend-tests/draai.sh                          # bouwt, installeert en test alles in Chromium
    ./frontend-tests/draai.sh webkit                   # idem, in de motor van Safari op iPhone-formaat
    cargo build --locked && cd frontend-tests && npx playwright test --project=chromium collectie.spec.js -g "deel van de naam"

Het laatste commando werkt pas nadat `draai.sh` één keer heeft gedraaid. De tests gebruiken `target/debug/platenkast` en
de frontend zit in die binary: bouw dus opnieuw na elke wijziging in `static/`.

CI (`.github/workflows/controle.yml`) controleert ook de scripts:

    shellcheck -x deploy/*.sh frontend-tests/*.sh
    for f in ct/*.sh install/*.sh; do bash -n "$f"; done
    for f in static/app.js static/thema.js; do node --check "$f"; done

De Rust-versie staat vast in `rust-toolchain.toml`. Pas bij een nieuwe versie ook `rust-version` in `Cargo.toml` aan.

## Architectuur

`docs/ONTWERP.md` beschrijft de modules en waarom er bewust geen PostgreSQL, SQLx, React, TypeScript, accounts of
Swagger UI is. Lees dat voordat je zoiets voorstelt.

**Backend.** `main.rs` bevat `AppState`, de collectie-API en de router; andere modules leveren hun eigen handlers. Er is
één SQLite-verbinding achter een gewone `std::sync::Mutex`: houd die nooit vast over een `.await`. Handlers halen eerst
externe gegevens op en pakken de database daarna kort. Vier achtergrondtaken starten in `start()`: `nacht::bewaak`
(automatische back-ups), `apple::bewaak` (opzoeken bij Apple Music), `artiest::bewaak` (artiesten van oudere albums
aanvullen bij Discogs) en `backup::bewaak` (verlopen imports opruimen).

**Fouten.** Handlers geven `Res<T>`. Elke andere fout wordt met `?` vanzelf een 500: de oorzaak gaat naar het logboek en
de gebruiker ziet alleen een foutnummer. Gebruik `AppError::new(status, melding)` als de gebruiker de melding moet zien.

**Login.** `login::bewaak` schermt alles af wat niet in `login::open` staat en eist op elke wijziging de header
`X-Platenkast`. De functie `api()` in de frontend stuurt die mee.

**Zoeken.** `zoek.rs` registreert de SQL-functie `past(...)` op de verbinding; daardoor tellen hoofdletters, accenten en
leestekens niet mee. Open een database daarom via `db::init`, of in tests via `db::setup`.

**Apple Music.** `apple.rs` doet netwerk en API, `koppel.rs` is puur rekenwerk dat bepaalt of album en nummers
overeenkomen, en `db.rs` bewaart de uitkomst. Alle verzoeken gaan door één wachtrij met 3,5 seconde ertussen, vanwege de
limiet van Apple. Een storing mag nooit als "niet gevonden" worden opgeslagen. Links worden niet bewaard maar gemaakt uit
land en ID.

**Artiesten.** Albums bewaren de Discogs-nummers van hun artiesten (`release_artiesten`); `artiest.rs` vult die aan voor
oudere albums en haalt via `wiki.rs` (Wikidata P1953, dan nl- of en-Wikipedia) een korte tekst op. Artiest 194 is
*Various* en krijgt geen tekst. Ook hier: een storing wordt nooit als "geen artikel" bewaard.

**Export en import.** `backup.rs` serialiseert `db::Release` rechtstreeks, en `nacht.rs` gebruikt dezelfde export. Een
nieuw veld op een album raakt dus ook het exportformaat; oude exports moeten leesbaar blijven. Importeren gaat in twee
stappen (uploaden, bevestigen) en verandert niets als er iets misgaat.

**Frontend.** `static/app.js` is gewone JavaScript zonder bouwstap: een hash-router (`route()`) kiest een
`view...`-functie, die met de hulpfunctie `h()` DOM-elementen in `#app` zet. Geef tekst van Discogs of Apple altijd als
kind aan `h()`, nooit als HTML. De speler van Apple staat buiten `#app`, zodat muziek doorspeelt tijdens het bladeren.

## Waar je op moet letten

- **Nieuw API-adres:** geef het een `#[utoipa::path]`, meld het aan in `api()` in `main.rs` en zet het in `docs/API.md`.
  `alles_vraagt_om_een_login` zakt als het adres daar ontbreekt of zonder login bereikbaar is.
- **Nieuw statisch bestand:** wordt ingebouwd met `include_str!`/`include_bytes!` en heeft een eigen route nodig. Is het
  ook op het inlogscherm nodig, zet het dan in `login::open`.
- **Content-Security-Policy** (`kop.rs`): geen inline scripts of stijl. Zet stijl vanuit JavaScript met
  `el.style.setProperty`, niet met een `style`-attribuut. De browsertests zakken bij elke CSP- of scriptfout.
- **Databasewijziging:** altijd een nieuw bestand in `database/migrations/`, aangemeld in `MIGRATIES` in `migratie.rs`.
  Wijzig een uitgebrachte migratie nooit.
- **Nieuwe instelling:** ook in `config/platenkast.example.env` en `docs/CONFIGURATION.md`.
- **Externe diensten in tests:** nooit de echte. `DISCOGS_API_URL`, `APPLE_API_URL`, `WIKIDATA_API_URL` en
  `WIKIPEDIA_API_URL` wijzen naar een nagemaakte server (`frontend-tests/hulp/kast.js`); de Rust-tests hebben
  `nep_apple`, `nep_discogs` en `nep_wiki` in `api_tests.rs`.

## Uitbrengen

De versie staat in `Cargo.toml` en `Cargo.lock`, en verschijnt op de pagina en in de adressen van CSS en JavaScript
(tegen oude caches). De commit heet `Platenkast X.Y.Z: omschrijving`, de tag `vX.Y.Z`; CI weigert een tag die afwijkt van
`Cargo.toml`. `deploy/update.sh` installeert de nieuwste GitHub-release en bouwt die op de server van de gebruiker. Wacht
met een release daarom tot *Controle* groen is.

`deploy/activeer.sh` gebruikt `/api/health` (status en versie) om te bepalen of een update is gelukt, en zet anders de
vorige versie met database terug. Verander de vorm van dat antwoord dus niet zomaar.
