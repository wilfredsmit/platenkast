#!/usr/bin/env bash
# Bouwt Platenkast en test de frontend in een echte browser. Nodig: Rust en Node.js 20.15 of nieuwer.
# Gebruik: ./frontend-tests/draai.sh [chromium|webkit]     (webkit is de motor van Safari)
set -euo pipefail
browser="${1:-chromium}"
cd "$(dirname "$0")/.."
cargo build --locked
cd frontend-tests
npm ci --no-audit --no-fund
# Op GitHub horen ook de systeembibliotheken erbij; op je eigen computer vraagt dat om een wachtwoord.
if [ -n "${CI:-}" ]; then
  npx playwright install --with-deps "$browser"
elif [ -z "${CHROME_PAD:-}" ]; then
  npx playwright install "$browser"
fi
npx playwright test --project="$browser"
