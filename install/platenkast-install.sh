#!/usr/bin/env bash

# Copyright (c) 2021-2026 community-scripts ORG
# Author: wilfredsmit
# License: MIT | https://github.com/community-scripts/ProxmoxVE/raw/main/LICENSE
# Source: https://github.com/wilfredsmit/platenkast

source /dev/stdin <<<"$FUNCTIONS_FILE_PATH"
color
verb_ip6
catch_errors
setting_up_container
network_check
update_os

msg_info "Installing Dependencies"
$STD apt install -y \
  build-essential \
  ca-certificates
msg_ok "Installed Dependencies"

fetch_and_deploy_gh_release "platenkast" "wilfredsmit/platenkast" "tarball"

# De Rust-versie staat in de broncode zelf, zodat elke release met de juiste versie wordt gebouwd.
RUST_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"$/\1/p' /opt/platenkast/rust-toolchain.toml)" RUST_PROFILE="minimal" setup_rust

msg_info "Building Platenkast (this takes a few minutes)"
cd /opt/platenkast
$STD cargo build --release --locked
install -m 0755 target/release/platenkast /usr/local/bin/platenkast
msg_ok "Built Platenkast"

msg_info "Configuring Platenkast"
useradd --system --home-dir /var/lib/platenkast --shell /usr/sbin/nologin platenkast
install -d -o platenkast -g platenkast /var/lib/platenkast
(
  umask 077
  cat <<EOF >/etc/platenkast.env
DISCOGS_TOKEN=${var_discogs_token:-}
BIND=0.0.0.0:8080
EOF
)
msg_ok "Configured Platenkast"

msg_info "Creating Service"
cat <<EOF >/etc/systemd/system/platenkast.service
[Unit]
Description=Platenkast (music collection)
After=network-online.target
Wants=network-online.target

[Service]
User=platenkast
Group=platenkast
EnvironmentFile=/etc/platenkast.env
Environment=DATA_DIR=/var/lib/platenkast
ExecStart=/usr/local/bin/platenkast
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/platenkast

[Install]
WantedBy=multi-user.target
EOF
systemctl enable -q --now platenkast
msg_ok "Created Service"

if [[ -z "${var_discogs_token:-}" ]]; then
  echo "Geen Discogs-token opgegeven: zet DISCOGS_TOKEN in /etc/platenkast.env en draai 'systemctl restart platenkast'."
fi

motd_ssh
customize
cleanup_lxc
