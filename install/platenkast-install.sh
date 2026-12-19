#!/usr/bin/env bash

# Copyright (c) 2026 wilfredsmit
# Author: wilfredsmit
# License: GPL-3.0 | https://github.com/wilfredsmit/platenkast/blob/main/LICENSE
# Gebaseerd op het sjabloon van community-scripts (Copyright (c) 2021-2026 community-scripts ORG, MIT):
# https://github.com/community-scripts/ProxmoxVE/raw/main/LICENSE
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
msg_ok "Built Platenkast"

# Maakt de gebruiker, instellingen en service aan, start de app en controleert of die werkt.
msg_info "Activating Platenkast"
DISCOGS_TOKEN="${var_discogs_token:-}" $STD bash deploy/activeer.sh
msg_ok "Activated Platenkast"

if [[ -z "${var_discogs_token:-}" ]]; then
  echo "Geen Discogs-token opgegeven: zet DISCOGS_TOKEN in /etc/platenkast.env en draai 'systemctl restart platenkast'."
fi

motd_ssh
customize
cleanup_lxc
