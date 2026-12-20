#!/usr/bin/env bash
# Zet de versie van vóór de laatste update terug. Draai dit als root. Nog een keer uitvoeren draait het weer om.
# Je collectie blijft zoals hij is, tenzij de oude versie de nieuwere database niet kan lezen. Dan vraagt het script
# of de databasekopie van vóór de update terug mag; alles wat je daarna hebt gewijzigd raak je dan kwijt.
# Gebruik: ./deploy/terug.sh [--ja] [--met-database]     (zonder vragen te stellen)
set -euo pipefail

hoofd() {
  local ja="" met_database="" nu oud antwoord=""
  # shellcheck source=deploy/lib.sh
  . "$(dirname "$0")/lib.sh"
  for a in "$@"; do
    case "$a" in --ja) ja=1 ;; --met-database) met_database=1 ;; *) stop_met "onbekende optie: $a" ;; esac
  done
  als_root
  [ -x "$VORIGE/platenkast" ] || stop_met "er is geen vorige versie bewaard."
  ! cmp -s "$BIN" "$VORIGE/platenkast" || stop_met "de bewaarde versie is dezelfde als de huidige; er is niets om naar terug te gaan."
  nu="$(draaiende_versie)"
  oud="$(cat "$VORIGE/versie")"

  echo "Nu: versie $nu. Terug naar: versie $oud, bewaard op $(date -r "$VORIGE/versie" '+%d-%m-%Y %H:%M')."
  if [ -z "$ja" ]; then
    read -rp "Doorgaan? [j/N] " antwoord || true
    [[ "$antwoord" =~ ^[jJ] ]] || stop_met "gestopt; er is niets gewijzigd."
  fi

  trap 'weer_aan ""' EXIT
  systemctl stop platenkast || true
  bewaar "$LIB/bezig" "$nu"
  # Vanaf hier is de huidige versie compleet bewaard. De database hoeft pas terug als die is vervangen.
  trap 'weer_aan "$LIB/bezig"' EXIT
  zet_programma_terug "$VORIGE"
  start_service || true
  if ! wacht_op_gezond ""; then
    toon_logboek
    systemctl stop platenkast || true
    if [ -z "$met_database" ] && [ -z "$ja" ]; then
      echo
      echo "Versie $oud kan niet starten met de huidige database."
      echo "De databasekopie van vóór de update kan terug. Alles wat je DAARNA hebt toegevoegd of gewijzigd, ben je dan kwijt."
      read -rp "Databasekopie terugzetten? [j/N] " antwoord || true
      [[ ! "$antwoord" =~ ^[jJ] ]] || met_database=1
    fi
    if [ -n "$met_database" ]; then
      trap 'weer_aan "$LIB/bezig" ja' EXIT
      zet_database_terug "$VORIGE"
      start_service || true
    fi
    if [ -z "$met_database" ] || ! wacht_op_gezond ""; then
      systemctl stop platenkast || true
      zet_programma_terug "$LIB/bezig"
      zet_database_terug "$LIB/bezig"
      trap - EXIT
      rm -rf "$LIB/bezig"
      start_service || true
      wacht_op_gezond "" || stop_met "versie $nu start ook niet meer. Kijk in: journalctl -u platenkast"
      stop_met "teruggaan is niet gelukt; versie $nu draait weer, met je huidige collectie."
    fi
  fi
  trap - EXIT
  rm -rf "$VORIGE"
  mv "$LIB/bezig" "$VORIGE"
  meld "versie $oud draait weer. Versie $nu is bewaard; dit script nog eens uitvoeren zet die terug."
}
hoofd "$@"
exit
