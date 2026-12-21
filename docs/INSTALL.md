# Installeren en beheren

## LXC of VM?

**Een unprivileged LXC met Debian 13 heeft de voorkeur.** Platenkast is één klein programma zonder eigen kernelmodules
of hardware. Een container start sneller, gebruikt minder geheugen en schijfruimte en is in Proxmox even makkelijk te
back-uppen. Een VM werkt net zo goed en is logisch als je die al hebt, of als je volledige scheiding van de host wilt.
De app gebruikt niets dat alleen in een VM kan.

Bouwen vraagt ongeveer 2 GB geheugen en enkele minuten. Voor alleen draaien is veel minder nodig, maar bij elke update
wordt er opnieuw gebouwd.

## Nieuwe LXC met het community-script (aanbevolen)

Draai dit als root in de shell van de Proxmox-host:

    bash -c "$(curl -fsSL https://raw.githubusercontent.com/wilfredsmit/community-scripts/main/ct/platenkast.sh)"

Zie [community-scripts](https://github.com/wilfredsmit/community-scripts) voor de opties.

## Bestaande Debian 13: LXC of VM

Bij een VM kies je een minimale installatie van Debian 13, zonder grafische omgeving. Daarna, als root:

    apt update && apt install -y git
    git clone https://github.com/wilfredsmit/platenkast.git /opt/platenkast
    /opt/platenkast/deploy/install.sh

Het script controleert of dit Debian 13 is, installeert wat nodig is, bouwt de app, maakt de gebruiker, instellingen en
service aan en controleert daarna of de app en de database werken. Opnieuw uitvoeren kan altijd: bestaande gegevens en
instellingen blijven staan.

`deploy/create-lxc.sh` maakt vanaf de Proxmox-host zelf een LXC aan, zonder community-scripts. Geef een tar.gz van dit
project mee; de instellingen staan bovenin dat script.

## Na de installatie

1. Open `http://<ip-adres>:8080` **en kies meteen een wachtwoord**. Wie de app als eerste opent, kiest het.
2. Zet je Discogs-token in `/etc/platenkast.env` (discogs.com, Settings, Developers, *Generate new token*) en draai
   `systemctl restart platenkast`.
3. Staat je Apple Music-abonnement niet in Nederland, zet dan ook `APPLE_LAND` in dat bestand, of `uit` als je het niet
   gebruikt.
4. Zet er een reverse proxy met HTTPS voor, zie hieronder.
5. Voeg je eerste album toe via *Toevoegen*:

<img src="schermen/telefoon.jpg" alt="Toevoegen op een telefoon, met scannen via de camera" width="260">

De installatie zet geen firewall aan. Gebruik je er een, open dan poort 8080 alleen voor je eigen netwerk of proxy.

## Reverse proxy en HTTPS

Voor live scannen met de camera is HTTPS nodig; een foto van een barcode werkt ook zonder. Voor nginx:

    location / {
        proxy_pass http://<ip-adres>:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto $scheme;
        client_max_body_size 4g;
        proxy_request_buffering off;
        proxy_read_timeout 600s;
    }

- `X-Forwarded-Proto` zorgt dat de login-cookie alleen via HTTPS te gebruiken is.
- `client_max_body_size` is nodig om een grote export te kunnen importeren.
- Laat de proxy de hoezen niet zelf bewaren (in Nginx Proxy Manager: *Cache Assets* uit). Anders kan die ze ook zonder
  login tonen.
- HSTS stuurt de app niet mee, omdat hij ook zonder HTTPS bereikbaar is. Zet dat zo nodig in de proxy.

## Bijwerken

| Geïnstalleerd met | Opdracht in de container of VM |
|---|---|
| community-script | `update` |
| `deploy/install.sh` | `/opt/platenkast/deploy/update.sh` |

`update.sh` kan ook een bepaalde versie installeren: `update.sh 0.10.0`.

De oude versie blijft draaien tot de nieuwe is gebouwd. Daarna wordt de vorige versie bewaard, met een kopie van de
database. Start de nieuwe niet goed, dan komt de vorige **vanzelf** terug en meldt het script dat de update is mislukt.
Dat geldt ook als het script halverwege afbreekt, bijvoorbeeld door een volle schijf: de app gaat dan weer aan. Maak ruimte
vrij en probeer het opnieuw.

Alleen als ook het terugzetten van de database niet lukt, blijft de app uit. Het script noemt dan de map waarin je database
nog staat. Maak eerst ruimte vrij en zet hem daarna terug, hier vanuit `vorige`:

    cd /var/lib/platenkast
    mkdir -p oud && mv platenkast.db* oud/
    for f in /usr/local/lib/platenkast/vorige/platenkast.db*; do
      install -o platenkast -g platenkast -m 0640 "$f" .
    done
    systemctl start platenkast

## Terug naar de vorige versie

    /opt/platenkast/deploy/terug.sh

Dit zet het programma en de service van vóór de laatste update terug. Je collectie blijft zoals hij is. Alleen als de
oude versie de nieuwere database niet kan lezen, vraagt het script of de databasekopie van vóór de update terug mag.
Alles wat je na die update hebt gewijzigd, ben je dan kwijt. Het script nog eens uitvoeren draait het weer om.

Er wordt één vorige versie bewaard, in `/usr/local/lib/platenkast/vorige`. Nog verder terug gaat met een back-up van de
container, of met `update.sh <versie>` en een databasekopie uit de map met back-ups.

## Back-ups

Elke nacht na 03:00 maakt Platenkast zelf een volledige export in `/var/lib/platenkast/backups`, maar alleen als er iets
is gewijzigd. De laatste vijf blijven bewaard; een gemiste nacht wordt ingehaald. Downloaden en terugzetten gaat via
*Export en import*, in het menu rechtsboven (op een telefoon onderaan elke pagina).

Deze back-ups staan op dezelfde schijf als de collectie. Neem de container of VM daarom ook mee in de back-up van
Proxmox, of kies een andere map, zie [CONFIGURATION.md](CONFIGURATION.md).

Kopieer `/var/lib/platenkast` niet terwijl de app draait: de database kan dan onvolledig zijn. Stop eerst de service.

Vóór een wijziging in de databasestructuur komt er bovendien een kopie in die map, zoals
`platenkast-voor-migratie-1-naar-2.db`. Die worden niet automatisch opgeruimd. Zo zet je er een met de hand terug:

    systemctl stop platenkast
    cd /var/lib/platenkast
    mkdir -p oud && mv platenkast.db* oud/
    install -o platenkast -g platenkast -m 0640 backups/platenkast-voor-migratie-X-naar-Y.db platenkast.db
    systemctl start platenkast

## Wachtwoord vergeten

    runuser -u platenkast -- env DATA_DIR=/var/lib/platenkast platenkast wachtwoord

Je collectie blijft staan; alle apparaten worden uitgelogd.

## Verwijderen

    /opt/platenkast/deploy/uninstall.sh

Je collectie, back-ups en instellingen blijven staan; opnieuw installeren pakt ze weer op. Met `--alles` worden ook die
gewist, na een extra bevestiging. Staat er niets anders in de container, dan is de container zelf verwijderen in Proxmox
het eenvoudigst.

## Problemen oplossen

| Wat | Opdracht |
|---|---|
| Draait de service? | `systemctl status platenkast` |
| Logboek | `journalctl -u platenkast -n 50` |
| Alleen fouten | `journalctl -u platenkast \| grep -E 'ERROR\|WARN'` |
| Foutnummer uit de app opzoeken | `journalctl -u platenkast \| grep <foutnummer>` |
| Werken de app en de database? | `curl http://localhost:8080/api/health` |

Lukt starten tien keer achter elkaar niet, dan stopt systemd met proberen. Los de oorzaak op en draai:

    systemctl reset-failed platenkast && systemctl start platenkast

## Wat staat waar

| Pad | Inhoud |
|---|---|
| `/etc/platenkast.env` | instellingen, alleen leesbaar voor root |
| `/var/lib/platenkast` | database, hoezen en back-ups, alleen toegankelijk voor de app |
| `/usr/local/bin/platenkast` | het programma |
| `/usr/local/lib/platenkast` | de vorige versie |
| `/opt/platenkast` | broncode, wordt bij elke update vervangen |
