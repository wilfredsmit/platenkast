#!/usr/bin/env bash
# Verwijdert Platenkast. Draai dit als root.
# Zonder opties blijven je collectie, back-ups en instellingen staan; opnieuw installeren pakt die weer op.
# Gebruik: ./deploy/uninstall.sh [--alles]     (--alles wist ook de collectie, back-ups en instellingen)
set -euo pipefail

hoofd() {
  local alles="" data antwoord="" backups
  # shellcheck source=deploy/lib.sh
  . "$(dirname "$0")/lib.sh"
  case "${1:-}" in "") ;; --alles) alles=1 ;; *) stop_met "onbekende optie: $1" ;; esac
  als_root
  data="$(data_dir)"
  backups="$(instelling BACKUP_DIR "$data/backups")"

  if [ -n "$alles" ]; then
    # Nooit een map wissen die niet herkenbaar van Platenkast is.
    data="$(realpath -m "$data")"
    [ ! -d "$data" ] || [ -f "$data/platenkast.db" ] || stop_met "in $data staat geen database van Platenkast; die map wis ik niet."
    echo "Dit wist Platenkast, $INSTELLINGEN en ALLES in $data: je collectie, hoezen en back-ups."
    echo "Dit is niet terug te draaien. Download zo nodig eerst een export."
    read -rp "Typ 'wis alles' om door te gaan: " antwoord || true
    [ "$antwoord" = "wis alles" ] || stop_met "gestopt; er is niets gewijzigd."
  else
    echo "Dit verwijdert het programma en de service. Je collectie ($data) en instellingen ($INSTELLINGEN) blijven staan."
    read -rp "Doorgaan? [j/N] " antwoord || true
    [[ "$antwoord" =~ ^[jJ] ]] || stop_met "gestopt; er is niets gewijzigd."
  fi

  systemctl disable --now platenkast 2>/dev/null || true
  rm -f "$SERVICE" "$BIN"
  systemctl daemon-reload
  systemctl reset-failed platenkast 2>/dev/null || true
  rm -rf "$LIB"
  # Het versiebestand van het community-script; anders denkt die dat de app er nog is.
  rm -f "${HOME:-/root}/.platenkast"
  cd /
  if grep -qs '^name = "platenkast"$' /opt/platenkast/Cargo.toml; then rm -rf /opt/platenkast; fi

  if [ -n "$alles" ]; then
    # De inhoud, en dan de map zelf: die kan een koppelpunt zijn en is dan niet te verwijderen.
    if [ -d "$data" ]; then
      find "$data" -mindepth 1 -delete
      rmdir "$data" 2>/dev/null || true
    fi
    rm -rf /etc/systemd/system/platenkast.service.d
    rm -f "$INSTELLINGEN"
    userdel platenkast 2>/dev/null || true
    meld "Platenkast is verwijderd, met alle gegevens"
    case "$backups/" in "$data"/*) ;; *) echo "De back-ups in $backups heb ik laten staan." ;; esac
  else
    meld "Platenkast is verwijderd; je collectie en instellingen staan er nog"
  fi
  echo "Rust en build-essential zijn niet verwijderd, omdat andere programma's ze kunnen gebruiken."
}
hoofd "$@"
exit
