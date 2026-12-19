#!/usr/bin/env bash
# Werkt Platenkast bij naar de nieuwste release van GitHub, of naar een bepaalde versie. Draai dit als root.
# Gebruik: ./deploy/update.sh [0.10.0]
# Geïnstalleerd met het community-script? Gebruik dan gewoon de opdracht `update`.
set -euo pipefail

# In een functie, want dit bestand wordt tijdens het uitvoeren zelf vervangen.
hoofd() {
  local repo=https://github.com/wilfredsmit/platenkast doel=/opt/platenkast versie="${1:-}" werk
  [ "$(id -u)" = 0 ] || { echo "FOUT: draai dit script als root." >&2; exit 1; }
  if [ -z "$versie" ]; then
    versie="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$repo/releases/latest")"
    versie="${versie##*/}"
  fi
  versie="${versie#v}"
  [[ "$versie" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "FOUT: geen geldige versie: $versie" >&2; exit 1; }

  werk="$(mktemp -d /opt/platenkast-update.XXXXXX)"
  # shellcheck disable=SC2064
  trap "rm -rf '$werk'" EXIT
  echo "== Platenkast $versie ophalen"
  curl -fsSL -o "$werk/bron.tar.gz" "$repo/archive/refs/tags/v$versie.tar.gz" ||
    { echo "FOUT: versie $versie is niet op te halen. Bestaat die, en is er internet?" >&2; exit 1; }
  tar xzf "$werk/bron.tar.gz" -C "$werk" --strip-components=1
  rm -f "$werk/bron.tar.gz"
  [ -f "$werk/deploy/install.sh" ] || { echo "FOUT: de download is niet compleet." >&2; exit 1; }
  chmod 755 "$werk"
  # Alleen broncode; instellingen en gegevens staan ergens anders.
  rm -rf "$doel"
  mv "$werk" "$doel"
  cd "$doel"
  bash deploy/install.sh
}
hoofd "$@"
exit
