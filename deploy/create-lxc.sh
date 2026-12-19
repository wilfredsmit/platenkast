#!/usr/bin/env bash
# Draait op de PROXMOX-HOST (als root). Maakt een Debian 13 LXC en installeert Platenkast.
# Gebruik: DISCOGS_TOKEN=xxxx ./deploy/create-lxc.sh [pad/naar/platenkast.tar.gz]
# Overschrijfbaar: CTID, CT_NAME, STORAGE, TEMPLATE_STORAGE, BRIDGE, DISK_GB, MEMORY, CORES
set -euo pipefail
TARBALL="${1:-./platenkast.tar.gz}"
[ -f "$TARBALL" ] || { echo "Tarball niet gevonden: $TARBALL" >&2; exit 1; }
CTID="${CTID:-$(pvesh get /cluster/nextid)}"
CT_NAME="${CT_NAME:-platenkast}"
STORAGE="${STORAGE:-local-lvm}"
TEMPLATE_STORAGE="${TEMPLATE_STORAGE:-local}"
BRIDGE="${BRIDGE:-vmbr0}"
DISK_GB="${DISK_GB:-8}"
MEMORY="${MEMORY:-2048}"   # de Rust-build heeft ~2 GB nodig; daarna kun je dit verlagen
CORES="${CORES:-2}"

pveam update >/dev/null
TEMPLATE="$(pveam available --section system | awk '/debian-13-standard/ {print $2}' | sort -V | tail -1)"
[ -n "$TEMPLATE" ] || { echo "Geen Debian 13-template gevonden via pveam" >&2; exit 1; }
grep -q "$TEMPLATE" < <(pveam list "$TEMPLATE_STORAGE") || pveam download "$TEMPLATE_STORAGE" "$TEMPLATE"

pct create "$CTID" "$TEMPLATE_STORAGE:vztmpl/$TEMPLATE" \
  --hostname "$CT_NAME" --ostype debian --unprivileged 1 --features nesting=1 \
  --cores "$CORES" --memory "$MEMORY" --swap 512 --rootfs "$STORAGE:$DISK_GB" \
  --net0 "name=eth0,bridge=$BRIDGE,ip=dhcp" --onboot 1
pct start "$CTID"

echo "Wachten op netwerk in CT $CTID..."
for _ in $(seq 1 30); do
  pct exec "$CTID" -- getent hosts deb.debian.org >/dev/null 2>&1 && break
  sleep 2
done

pct push "$CTID" "$TARBALL" /root/platenkast.tar.gz
pct exec "$CTID" -- bash -c "mkdir -p /opt/platenkast && tar xzf /root/platenkast.tar.gz -C /opt/platenkast --strip-components=1"
pct exec "$CTID" -- env DISCOGS_TOKEN="${DISCOGS_TOKEN:-}" /opt/platenkast/deploy/install.sh
echo "Container $CTID ($CT_NAME) klaar: http://$(pct exec "$CTID" -- hostname -I | awk '{print $1}'):8080"
