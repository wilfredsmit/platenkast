# shellcheck shell=bash
# Gedeelde functies voor activeer.sh, terug.sh en uninstall.sh. Niet los uitvoeren.

BIN=/usr/local/bin/platenkast
SERVICE=/etc/systemd/system/platenkast.service
INSTELLINGEN=/etc/platenkast.env
LIB=/usr/local/lib/platenkast
# shellcheck disable=SC2034
VORIGE=$LIB/vorige

meld() { echo "== $*"; }
stop_met() { echo "FOUT: $*" >&2; exit 1; }
als_root() { [ "$(id -u)" = 0 ] || stop_met "draai dit script als root."; }

# Waarde uit /etc/platenkast.env, of de standaardwaarde.
instelling() {
  local w=""
  [ -f "$INSTELLINGEN" ] && w="$(sed -n "s/^$1=//p" "$INSTELLINGEN" | tail -1 | sed "s/^[\"']//; s/[\"']\$//")"
  echo "${w:-$2}"
}
data_dir() { instelling DATA_DIR /var/lib/platenkast; }

adres() {
  local bind host
  bind="$(instelling BIND 0.0.0.0:8080)"
  host="${bind%:*}"
  case "$host" in 0.0.0.0) host=127.0.0.1 ;; "[::]") host="[::1]" ;; esac
  echo "http://$host:${bind##*:}"
}

start_service() {
  systemctl daemon-reload
  systemctl reset-failed platenkast 2>/dev/null || true
  systemctl restart platenkast
}

# Wacht hooguit een minuut tot de app en de database antwoorden; $1 = verwachte versie (leeg = elke versie).
wacht_op_gezond() {
  local antwoord
  for _ in $(seq 1 60); do
    antwoord="$(curl --noproxy '*' -fsS -m 5 "$(adres)/api/health" 2>/dev/null || true)"
    case "$antwoord" in *'"status":"ok"'*"\"versie\":\"${1:-}"*) return 0 ;; esac
    # Na te veel mislukte starts geeft systemd het op; dan heeft wachten geen zin.
    ! systemctl is-failed -q platenkast || return 1
    sleep 1
  done
  return 1
}

# Versie van de draaiende app, of "onbekend".
draaiende_versie() {
  local v
  v="$(curl --noproxy '*' -s -m 5 "$(adres)/api/health" 2>/dev/null | sed -n 's/.*"versie":"\([0-9][^"]*\)".*/\1/p' || true)"
  echo "${v:-onbekend}"
}

# Bewaart programma, service en database in map $1; $2 = versie. De service moet gestopt zijn.
bewaar() {
  local data f
  data="$(data_dir)"
  rm -rf "$1"
  install -d -m 0700 "$1"
  cp -p "$BIN" "$1/platenkast"
  [ ! -f "$SERVICE" ] || cp -p "$SERVICE" "$1/platenkast.service"
  # De -wal hoort bij de database: daarin kunnen de laatste wijzigingen nog staan.
  for f in platenkast.db platenkast.db-wal; do
    [ ! -f "$data/$f" ] || cp -p "$data/$f" "$1/$f"
  done
  echo "$2" >"$1/versie"
}

# Zet bestand $2 neer als $3, met rechten $1. Pas als het compleet is vervangt het de vorige; mislukt het, dan blijft die staan.
zet_neer() {
  if ! install -m "$1" "$2" "$3.nieuw" || ! mv -f "$3.nieuw" "$3"; then
    rm -f "$3.nieuw"
    return 1
  fi
}

zet_programma_terug() {
  zet_neer 0755 "$1/platenkast" "$BIN" || return 1
  [ ! -f "$1/platenkast.service" ] || zet_neer 0644 "$1/platenkast.service" "$SERVICE"
}

zet_database_terug() {
  local data f
  data="$(data_dir)"
  [ -f "$1/platenkast.db" ] || return 0
  # Eerst alles ernaast zetten: mislukt dat, bijvoorbeeld door een volle schijf, dan blijft de huidige database heel.
  for f in platenkast.db platenkast.db-wal; do
    if [ -f "$1/$f" ] && ! install -o platenkast -g platenkast -m 0640 "$1/$f" "$data/$f.terug"; then
      rm -f "$data/platenkast.db.terug" "$data/platenkast.db-wal.terug"
      return 1
    fi
  done
  rm -f "$data/platenkast.db" "$data/platenkast.db-wal" "$data/platenkast.db-shm"
  for f in platenkast.db platenkast.db-wal; do
    [ ! -f "$data/$f.terug" ] || mv -f "$data/$f.terug" "$data/$f" || return 1
  done
}

# Vangnet voor zolang de app stilstaat: trap 'weer_aan ...' EXIT. Breekt het script af, dan gaat de app toch weer aan.
# $1 = map met de versie die terug moet; leeg zolang het programma nog niet is vervangen. $2 = niet leeg: ook de database.
weer_aan() {
  trap - EXIT
  set +e
  echo "FOUT: het script is afgebroken terwijl de app stilstond. Is de schijf vol? Kijk met: df -h" >&2
  if [ -z "$1" ]; then
    rm -rf "$LIB/bezig" # een halve kopie
  else
    systemctl stop platenkast
    zet_programma_terug "$1"
    if [ -n "${2:-}" ] && ! zet_database_terug "$1"; then
      stop_met "de database is niet teruggezet en de app staat uit. Je collectie staat nog in $1. Zie 'Bijwerken' in docs/INSTALL.md om die terug te zetten."
    fi
  fi
  start_service
  wacht_op_gezond "" || stop_met "de app start niet. Kijk in: journalctl -u platenkast"
  [ "$1" != "$LIB/bezig" ] || rm -rf "$LIB/bezig"
  stop_met "het is niet gelukt; versie $(draaiende_versie) draait weer, met je collectie."
}

toon_logboek() { journalctl -u platenkast -n 15 --no-pager -o cat 2>/dev/null || true; }
