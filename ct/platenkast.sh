#!/usr/bin/env bash
# De repository waar dit script en install/ uit komen.
_CS_DEFAULT_URL="https://raw.githubusercontent.com/wilfredsmit/community-scripts/main"
_cs_boot="${COMMUNITY_SCRIPTS_CORE_DIR:-$(dirname "${BASH_SOURCE[0]}")/../../core}/core/build.func"
source "$_cs_boot" 2>/dev/null || source <(curl -fsSL "${COMMUNITY_SCRIPTS_CORE_URL:-https://raw.githubusercontent.com/community-scripts/core/main}/core/build.func")
# Copyright (c) 2026 wilfredsmit
# Author: wilfredsmit
# License: GPL-3.0 | https://github.com/wilfredsmit/platenkast/blob/main/LICENSE
# Gebaseerd op het sjabloon van community-scripts (Copyright (c) 2021-2026 community-scripts ORG, MIT):
# https://github.com/community-scripts/ProxmoxVE/raw/main/LICENSE
# Source: https://github.com/wilfredsmit/platenkast

APP="Platenkast"
var_tags="${var_tags:-music;media}"
var_cpu="${var_cpu:-2}"
var_ram="${var_ram:-2048}"
var_disk="${var_disk:-8}"
var_os="${var_os:-debian}"
var_version="${var_version:-13}"
#var_arm64="${var_arm64:-no}" # unset = ask the user; set yes/no only when verified
var_unprivileged="${var_unprivileged:-1}"

# Gelezen door install/platenkast-install.sh (Discogs-token, optioneel).
export var_discogs_token="${var_discogs_token:-}"

header_info "$APP"
variables
color
catch_errors

function update_script() {
  header_info
  check_container_storage
  check_container_resources

  if [[ ! -d /opt/platenkast ]]; then
    msg_error "No ${APP} Installation Found!"
    exit
  fi

  if check_for_gh_release "platenkast" "wilfredsmit/platenkast"; then
    # Configuratie (/etc/platenkast.env) en data (/var/lib/platenkast) staan buiten /opt/platenkast
    CLEAN_INSTALL=1 fetch_and_deploy_gh_release "platenkast" "wilfredsmit/platenkast" "tarball"

    # De oude versie blijft draaien tot de nieuwe klaar is; mislukt de bouw, dan verandert er niets.
    # De Rust-versie staat in de broncode zelf, zodat elke release met de juiste versie wordt gebouwd.
    RUST_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"$/\1/p' /opt/platenkast/rust-toolchain.toml)" RUST_PROFILE="minimal" setup_rust

    msg_info "Building ${APP} (this takes a few minutes)"
    cd /opt/platenkast
    $STD cargo build --release --locked
    msg_ok "Built ${APP}"

    # Bewaart de vorige versie, controleert de nieuwe en zet bij problemen de vorige terug.
    msg_info "Activating ${APP}"
    $STD bash deploy/activeer.sh
    msg_ok "Activated ${APP}"
    msg_ok "Updated successfully!"
  fi
  exit
}

start
build_container
description

msg_ok "Completed successfully!\n"
echo -e "${CREATING}${GN}${APP} setup has been successfully initialized!${CL}"
echo -e "${INFO}${YW} Access it using the following URL:${CL}"
echo -e "${TAB}${GATEWAY}${BGN}http://${IP}:8080${CL}"
echo -e "${INFO}${YW} Open it right away: the first visitor chooses the password.${CL}"
