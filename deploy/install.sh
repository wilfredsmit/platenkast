#!/usr/bin/env bash
# Installeert Platenkast op een schone Debian 13 (LXC of VM), als root. Opnieuw uitvoeren kan altijd.
# Gebruik: [DISCOGS_TOKEN=xxxx] ./deploy/install.sh
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=deploy/lib.sh
. deploy/lib.sh
als_root
# shellcheck disable=SC1091
(. /etc/os-release && [ "${ID:-}" = debian ] && [ "${VERSION_ID:-}" = 13 ]) ||
  stop_met "Platenkast is bedoeld voor Debian 13; dit is $(. /etc/os-release && echo "${PRETTY_NAME:-onbekend}")."

if [ ! -f "$INSTELLINGEN" ] && [ -z "${DISCOGS_TOKEN:-}" ] && [ -t 0 ]; then
  read -rp "Discogs-token (leeg laten om later in te vullen): " DISCOGS_TOKEN || true
fi

meld "benodigdheden installeren"
apt-get update
apt-get install -y --no-install-recommends build-essential ca-certificates curl
# Rust komt via rustup, in de versie uit rust-toolchain.toml. Een rustup die er al staat blijft in gebruik;
# het Debian-pakket vervangt anders de oudere cargo en rustc van Debian.
export PATH="${HOME:-/root}/.cargo/bin:$PATH"
command -v rustup >/dev/null || apt-get install -y --no-install-recommends rustup
rustup toolchain install --profile minimal "$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)"

meld "Platenkast bouwen (dit duurt enkele minuten)"
cargo build --release --locked

DISCOGS_TOKEN="${DISCOGS_TOKEN:-}" bash deploy/activeer.sh
echo "Klaar. Open $(adres | sed "s/127\.0\.0\.1/$(hostname -I | awk '{print $1}')/") en kies meteen een wachtwoord."
