#!/usr/bin/env bash
# Neemt de zojuist gebouwde versie in gebruik, bij een eerste installatie en bij elke update.
# Werkt de nieuwe versie niet, dan komt de vorige vanzelf terug, met de database van vlak ervoor.
# Wordt aangeroepen door install.sh en door de community-scripts; zelf uitvoeren hoeft niet.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=deploy/lib.sh
. deploy/lib.sh
als_root

NIEUW=target/release/platenkast
[ -x "$NIEUW" ] || stop_met "$NIEUW ontbreekt; bouw eerst met cargo build --release --locked."
VERSIE="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"

id platenkast &>/dev/null || useradd --system --home-dir /var/lib/platenkast --shell /usr/sbin/nologin platenkast
# Alleen de app zelf mag erbij: in de database staan ook de hash van het wachtwoord en de sessies.
install -d -o platenkast -g platenkast -m 0750 /var/lib/platenkast

if [ ! -f "$INSTELLINGEN" ]; then
  (
    umask 077
    while IFS= read -r regel; do
      [ "$regel" != "DISCOGS_TOKEN=" ] || regel="DISCOGS_TOKEN=${DISCOGS_TOKEN:-}"
      printf '%s\n' "$regel"
    done <config/platenkast.example.env >"$INSTELLINGEN"
  )
  meld "instellingen gemaakt: $INSTELLINGEN"
fi

# Een service die met de hand is aangepast niet stilletjes overschrijven.
if [ -f "$SERVICE" ] && ! cmp -s "$SERVICE" deploy/platenkast.service; then
  som="$(sha256sum <"$SERVICE" | cut -d' ' -f1)"
  case "$som" in
  # De services van versie 0.9.0 en ouder, uit deploy/ en uit het community-script.
  0701a580fca0eb3e2fff26fb93ac3420803c4afe9d672879725e14fac3a53a74 | 2506013e26f051cb496166c9e917320213cfb241664123426a01f5b44e543e63) ;;
  *)
    if ! cmp -s "$SERVICE" "$LIB/platenkast.service"; then
      eigen="/etc/platenkast.service-$(date +%Y%m%d-%H%M%S)"
      cp -p "$SERVICE" "$eigen"
      meld "LET OP: de service was aangepast. Je versie is bewaard als $eigen;"
      meld "zet je aanpassingen over met: systemctl edit platenkast"
    fi
    ;;
  esac
fi

BEWAARD=""
if [ -x "$BIN" ] && ! cmp -s "$BIN" "$NIEUW"; then
  OUD="$(draaiende_versie)"
  trap 'weer_aan "${BEWAARD:+$VORIGE}"' EXIT
  systemctl stop platenkast 2>/dev/null || true
  # Pas na een geslaagde kopie vervangt die de vorige.
  bewaar "$LIB/bezig" "$OUD"
  rm -rf "$VORIGE"
  mv "$LIB/bezig" "$VORIGE"
  BEWAARD=ja
  meld "versie $OUD bewaard"
fi

zet_neer 0755 "$NIEUW" "$BIN"
install -D -m 0644 deploy/platenkast.service "$LIB/platenkast.service"
zet_neer 0644 deploy/platenkast.service "$SERVICE"
systemctl enable platenkast
trap - EXIT
start_service || true

if wacht_op_gezond "$VERSIE\""; then
  meld "Platenkast $VERSIE draait en de database werkt"
  exit 0
fi

echo "Platenkast $VERSIE start niet goed. Laatste regels uit het logboek:" >&2
toon_logboek >&2
[ -n "$BEWAARD" ] || stop_met "de installatie is niet gelukt; je gegevens zijn niet gewijzigd."
trap 'weer_aan "$VORIGE" ja' EXIT
systemctl stop platenkast || true
zet_programma_terug "$VORIGE"
zet_database_terug "$VORIGE"
trap - EXIT
start_service || true
if wacht_op_gezond ""; then stop_met "de update is teruggedraaid; versie $(cat "$VORIGE/versie") draait weer."; fi
stop_met "ook de vorige versie start niet. Kijk in: journalctl -u platenkast"
