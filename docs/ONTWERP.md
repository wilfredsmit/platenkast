# Ontwerpkeuzes

Waarom Platenkast zo in elkaar zit, en waar het bewust afwijkt van de oorspronkelijke opdracht.

## Opbouw

    database/migrations/   structuur van de database, per versie
    src/main.rs            opstarten, adressen en de collectie-API
    src/db.rs              databaselaag
    src/migratie.rs        migraties, met een kopie vooraf
    src/login.rs           wachtwoord, sessies en bewaking van alle adressen
    src/discogs.rs         koppeling met Discogs
    src/backup.rs          export en import
    src/nacht.rs           automatische back-ups
    src/zoek.rs            zoeken zonder op hoofdletters en accenten te letten
    src/fout.rs            vorm van fouten, en wat er in het logboek komt
    src/kop.rs             beveiligingskoppen
    src/gezondheid.rs      health-check
    src/opdracht.rs        de opdracht `platenkast wachtwoord`
    static/                frontend
    deploy/                installeren, bijwerken, terugzetten en verwijderen
    config/                voorbeeld van de instellingen
    frontend-tests/        tests in een echte browser

## SQLite in plaats van PostgreSQL

Eén eigenaar, weinig gelijktijdige wijzigingen en hooguit enkele duizenden albums. SQLite heeft geen eigen server nodig,
is één bestand en dus makkelijk te back-uppen. PostgreSQL wordt pas zinvol bij veel gelijktijdige gebruikers.

## rusqlite in plaats van SQLx

De opdracht noemt SQLx als voorkeur. `rusqlite` sluit directer aan op SQLite, levert SQLite mee en maakt eigen
zoekfuncties in SQL mogelijk. Alle waarden gaan als parameter mee, dus SQL-injectie is uitgesloten. Het nadeel is dat
query's pas bij het testen worden gecontroleerd, niet al bij het bouwen.

## Frontend zonder React en TypeScript

De opdracht noemt React en TypeScript als voorkeur. De frontend is gewone JavaScript en CSS zonder bouwstap. Daardoor is
er geen Node.js nodig op de server en zijn er geen honderden pakketten om bij te houden. Het nadeel is dat typefouten
niet vooraf worden gevonden en dat alles in één bestand staat. De tests in `frontend-tests/` vangen dat deels op: die
bedienen de app in Chrome en in de motor van Safari. Alleen daarvoor is Node.js nodig. Groeit de app flink, dan is dit het eerste om te herzien.

De frontend zit in het programma zelf ingebouwd, zodat frontend en backend altijd bij elkaar passen. Ze zijn daardoor
niet los van elkaar bij te werken. De scheiding zelf is er wel: de frontend gebruikt alleen de API.

## Eén wachtwoord, geen accounts

De collectie heeft één eigenaar. Accounts per persoon geven veel extra werk en weinig voordeel. Alles is standaard
afgeschermd; alleen wat uitdrukkelijk open staat is zonder login te zien.

## Geen Swagger UI

Die pagina botst met de strenge Content-Security-Policy. De OpenAPI-beschrijving is wel beschikbaar en in elk
Swagger-programma te openen.

## Discogs is de enige externe dienst

Alleen zoeken, toevoegen en hoezen ophalen gebruiken Discogs. Hoezen worden lokaal bewaard, dus bladeren werkt zonder
internet. Lettertype en barcodelezer zijn ingebouwd.

## Bouwen in de container

De app wordt in de container gebouwd, met de Rust-versie uit `rust-toolchain.toml` en de pakketten uit `Cargo.lock`. Zo
is geen aparte bouwserver nodig en werkt het op elke processor. Het nadeel: een update duurt enkele minuten en vraagt
ongeveer 2 GB geheugen.
