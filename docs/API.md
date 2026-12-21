# API van Platenkast

Alle adressen beginnen met `/api/v1`, behalve de health-check. De volledige beschrijving met alle velden staat na het
inloggen op `/api/v1/openapi.json` (OpenAPI 3.1). Dat bestand wordt uit de code gemaakt en is te openen in bijvoorbeeld
Swagger Editor.

## Afspraken

- **Login:** zonder geldige cookie antwoordt de API met 401, behalve op de adressen die hieronder als *open* staan.
- **Eigen header:** elk verzoek dat iets wijzigt (POST, PUT, PATCH, DELETE) heeft de header `X-Platenkast: 1` nodig,
  anders volgt 403. Andere sites kunnen die niet meesturen.
- **Fouten** zijn altijd JSON: `{"error": "leesbare melding", "code": "niet_gevonden"}`. Bij een interne fout (500) komt
  daar een `foutnummer` bij, waarmee je de oorzaak in het logboek terugvindt.

## Adressen

| Methode en adres | Wat het doet |
|---|---|
| `GET /api/health` | *Open.* Status van de app en de database: 200 of 503 |
| `GET /api/v1/login` | *Open.* Is er een wachtwoord, en ben je ingelogd? |
| `POST /api/v1/login` | *Open.* Inloggen: `{wachtwoord}` |
| `DELETE /api/v1/login` | Uitloggen op dit apparaat |
| `POST /api/v1/wachtwoord` | *Open.* Het eerste wachtwoord kiezen: `{wachtwoord}`; daarna 409 |
| `PUT /api/v1/wachtwoord` | Wijzigen: `{huidig, nieuw}`; logt andere apparaten uit |
| `GET /api/v1/releases` | Zoeken en bladeren: `q`, `medium`, `sort`, `limit`, `offset` |
| `POST /api/v1/releases` | Toevoegen vanaf Discogs: `{discogs_id, medium, barcode, notes}`; alleen `discogs_id` is verplicht |
| `GET /api/v1/releases/{id}` | Eén album met tracklist |
| `PATCH /api/v1/releases/{id}` | Wijzigen: `{medium, notes}` |
| `DELETE /api/v1/releases/{id}` | Verwijderen |
| `POST /api/v1/releases/{id}/cover` | Hoes (opnieuw) ophalen |
| `GET /api/v1/random` | Een willekeurig album |
| `GET /api/v1/artiesten/{id}` | Een artiest, op zijn Discogs-nummer, met zijn albums in de collectie |
| `GET /api/v1/discogs/search` | Zoeken op Discogs: `barcode`, `catno` of `q` |
| `GET /api/v1/discogs/img` | Afbeelding van Discogs doorgeven: `url` |
| `GET /api/v1/apple` | Voortgang van het opzoeken bij Apple Music, en de albums om na te kijken |
| `GET /api/v1/releases/{id}/apple` | Albums op Apple Music zoeken: `q` met zoekwoorden of een link |
| `PUT /api/v1/releases/{id}/apple` | Een album op Apple Music kiezen of bevestigen: `{album_id}` |
| `POST /api/v1/releases/{id}/apple` | Opnieuw laten opzoeken, op de achtergrond |
| `DELETE /api/v1/releases/{id}/apple` | Niet koppelen aan Apple Music |
| `GET /api/v1/export` | Export als zip: `media=CD,LP` |
| `POST /api/v1/import` | Import, stap 1: zip uploaden en controleren |
| `POST /api/v1/import/{id}` | Import, stap 2: verwerken, met `{overschrijven}` |
| `DELETE /api/v1/import/{id}` | Een upload weggooien |
| `GET /api/v1/backups` | De automatische back-ups |
| `GET /api/v1/backups/{name}` | Een automatische back-up downloaden |

De hoezen zelf staan op `/covers/{bestandsnaam}`, ook achter de login.

## Voorbeeld

    curl -c kast.txt -H 'X-Platenkast: 1' --json '{"wachtwoord":"..."}' http://<ip-adres>:8080/api/v1/login
    curl -b kast.txt 'http://<ip-adres>:8080/api/v1/releases?q=abba'
