# Ontwerpkeuzes

Waarom Platenkast zo in elkaar zit, en waar het bewust afwijkt van de oorspronkelijke opdracht.

## Opbouw

    database/migrations/   structuur van de database, per versie
    src/main.rs            opstarten, adressen en de collectie-API
    src/db.rs              databaselaag
    src/migratie.rs        migraties, met een kopie vooraf
    src/login.rs           wachtwoord, sessies en bewaking van alle adressen
    src/discogs.rs         koppeling met Discogs
    src/apple.rs           opzoeken bij Apple Music, op de achtergrond
    src/artiest.rs         artiestpagina, en artiesten en Wikipedia-teksten aanvullen op de achtergrond
    src/wiki.rs            korte tekst over een artiest uit Wikipedia, via Wikidata
    src/koppel.rs          bepaalt welk album en nummer bij elkaar horen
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

## Externe diensten: Discogs en Apple Music

Alleen zoeken, toevoegen en hoezen ophalen gebruiken Discogs. Apple Music is alleen voor afspelen en is uit te schakelen. Hoezen worden lokaal bewaard, dus bladeren werkt zonder
internet. Lettertype en barcodelezer zijn ingebouwd.

## Apple Music: zoeken en afspelen

Het opzoeken gaat via de openbare zoekdienst van Apple, zonder account of sleutel. Die staat ongeveer twintig verzoeken
per minuut toe, dus alles gaat door één wachtrij met 3,5 seconde ertussen. De voortgang staat in de database: na een
herstart of storing gaat het verder waar het was. Een storing telt nooit als "niet gevonden".

Een barcode is geen bewijs: Apple geeft onder dezelfde barcode soms meerdere uitgaven. Daarom vergelijkt de app titels en
speelduur per nummer. Bij twijfel is het een voorstel dat je zelf bevestigt. Ontbrekende nummers worden daarna los gezocht,
behalve bij livealbums, omdat je dan vaak de studioversie zou krijgen.

Het afspelen doet de speler van Apple in een kader. Die speelt alleen fragmenten van anderhalve minuut; voor het hele
nummer is er de link naar Apple Music. Een eigen speler (MusicKit) kan wel hele nummers afspelen, maar vraagt een betaald
ontwikkelaarsaccount en een geheime sleutel op de server. De opgeslagen ID's zijn daar later ook voor te gebruiken.
Links worden niet bewaard maar uit land en ID gemaakt, zodat een importbestand nooit een vreemde link kan binnenbrengen.

## Artiesten: Wikipedia in plaats van Last.fm

Elke artiest heeft een eigen pagina met je albums en een korte tekst uit Wikipedia. Discogs geeft elke artiest een
nummer, en Wikidata legt bij veel artiesten dat nummer vast (eigenschap P1953). Daarmee vindt de app het juiste artikel
zonder op naam te gokken: eerst het Nederlandse, anders het Engelse. Er is geen account of sleutel voor nodig, en de
tekst mag onder CC BY-SA 4.0 worden getoond, met de bron erbij.

Last.fm vraagt een eigen API-sleutel, staat alleen niet-commercieel gebruik toe en levert geen foto's meer. Zijn
biografieën komen bovendien grotendeels uit Wikipedia. MusicBrainz was in de proef vaak overbelast.

Het opzoeken gebeurt op de achtergrond, één artiest per paar seconden, en wordt bewaard: de pagina werkt dus zonder
internet. Na 90 dagen wordt een tekst opnieuw opgehaald. Een storing telt nooit als "geen artikel". Met
`ARTIEST_INFO=uit` gaat er niets naar Wikimedia.

## Bouwen in de container

De app wordt in de container gebouwd, met de Rust-versie uit `rust-toolchain.toml` en de pakketten uit `Cargo.lock`. Zo
is geen aparte bouwserver nodig en werkt het op elke processor. Het nadeel: een update duurt enkele minuten en vraagt
ongeveer 2 GB geheugen.
