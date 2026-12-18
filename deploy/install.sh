#!/usr/bin/env bash
# Draait BINNEN de Debian 13 LXC, als root. Opnieuw uitvoeren = updaten.
set -euo pipefail
[ "$(id -u)" = 0 ] || { echo "Draai dit script als root." >&2; exit 1; }
cd "$(dirname "$0")/.."

apt-get update
apt-get install -y --no-install-recommends cargo build-essential ca-certificates
cargo build --release --locked

id platenkast &>/dev/null || useradd --system --home-dir /var/lib/platenkast --shell /usr/sbin/nologin platenkast
install -d -o platenkast -g platenkast /var/lib/platenkast
install -m 0755 target/release/platenkast /usr/local/bin/platenkast

if [ ! -f /etc/platenkast.env ]; then
  TOKEN="${DISCOGS_TOKEN:-}"
  if [ -z "$TOKEN" ] && [ -t 0 ]; then
    read -rp "Discogs-token (leeg laten om later in te vullen): " TOKEN || true
  fi
  ( umask 077; printf 'DISCOGS_TOKEN=%s\nBIND=0.0.0.0:8080\n' "$TOKEN" > /etc/platenkast.env )
fi

install -m 0644 deploy/platenkast.service /etc/systemd/system/platenkast.service
systemctl daemon-reload
systemctl enable platenkast
systemctl restart platenkast
echo "Klaar. Open http://$(hostname -I | awk '{print $1}'):8080"
