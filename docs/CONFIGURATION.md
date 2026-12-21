# Instellingen

Alle instellingen staan in `/etc/platenkast.env`. De installatie maakt dat bestand één keer aan uit
[`config/platenkast.example.env`](../config/platenkast.example.env); updates laten het ongemoeid. Na een wijziging:

    systemctl restart platenkast

| Instelling | Standaard | Betekenis |
|---|---|---|
| `DISCOGS_TOKEN` | leeg | nodig om te zoeken, toe te voegen en hoezen op te halen; de rest werkt ook zonder |
| `APPLE_LAND` | `nl` | landcode van je Apple Music-abonnement, zoals `nl` of `se`; `uit` schakelt het opzoeken uit. Wat al is opgezocht verandert niet mee |
| `ARTIEST_INFO` | `aan` | `uit`: geen tekst over artiesten uit Wikipedia ophalen. Wat al is opgehaald blijft staan |
| `BIND` | `0.0.0.0:8080` | luisteradres en poort |
| `APP_NAME` | `Platenkast` | naam bovenaan de pagina en in het tabblad |
| `RUST_LOG` | `info` | logniveau: `error`, `warn`, `info` of `debug` |
| `DATA_DIR` | `/var/lib/platenkast` | map met de database en de hoezen |
| `BACKUP_KEEP` | `5` | aantal automatische back-ups dat bewaard blijft; `0` zet ze uit |
| `BACKUP_DIR` | `DATA_DIR/backups` | map voor de automatische back-ups en databasekopieën |
| `DISCOGS_API_URL` | `https://api.discogs.com` | alleen voor tests |
| `APPLE_API_URL` | `https://itunes.apple.com` | alleen voor tests |
| `WIKIDATA_API_URL` | `https://www.wikidata.org` | alleen voor tests |
| `WIKIPEDIA_API_URL` | `https://{taal}.wikipedia.org` | alleen voor tests |

Voor de tekst over artiesten stuurt Platenkast de Discogs-nummers van je artiesten naar Wikidata en de titels van hun
artikelen naar Wikipedia, vanaf het IP-adres van je server. Verder gaat er niets uit je collectie mee.

Start je het programma zelf, zonder service, dan is `DATA_DIR` standaard `./data`.

Het bestand is alleen leesbaar voor root, omdat het Discogs-token erin staat. Het wachtwoord van de app staat hier niet
in; dat staat als hash in de database.

## Een andere map voor gegevens of back-ups

De service mag alleen schrijven in `/var/lib/platenkast`. Geef een andere map daarom ook vrij. Voor back-ups op
`/mnt/backup/platenkast`:

1. Maak de map en geef die aan de app:

       install -d -o platenkast -g platenkast -m 0750 /mnt/backup/platenkast

2. Zet in `/etc/platenkast.env`: `BACKUP_DIR=/mnt/backup/platenkast`
3. Draai `systemctl edit platenkast` en zet daarin:

       [Service]
       ReadWritePaths=/mnt/backup/platenkast

4. Draai `systemctl restart platenkast`.

In een unprivileged LXC moet een gekoppelde map op de host van de juiste (verschoven) gebruiker zijn.

## De service aanpassen

Gebruik altijd `systemctl edit platenkast`. Het bestand `/etc/systemd/system/platenkast.service` zelf wordt bij elke
update vervangen. Had je dat toch aangepast, dan bewaart de update jouw versie als `/etc/platenkast.service-<datum>`.

De service is streng afgeschermd: de app heeft geen rechten van root en kan alleen bij wat hij nodig heeft. Wil je toch
een poort onder 1024 gebruiken, zoals `BIND=0.0.0.0:80`, zet dan in `systemctl edit platenkast`:

    [Service]
    CapabilityBoundingSet=CAP_NET_BIND_SERVICE
    AmbientCapabilities=CAP_NET_BIND_SERVICE
