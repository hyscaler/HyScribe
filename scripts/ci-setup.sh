#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Prepares a GitHub-hosted Linux runner for a gate (.github/actions/linux):
#   scripts/ci-setup.sh [cargo-tool@version ...]
# Installs the system packages the gates need and the named cargo tools into
# CARGO_HOME, which the job restores from the Actions cache, so a tool is
# compiled once and not again until its version changes. The Rust toolchain
# and its targets come from the action, which runs rustup first.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
# clang builds `ring` (ADR 0019); musl-dev gives wasmtime's C helpers musl's
# headers; jq, socat and curl are what the scripts call.
sudo apt-get update -qq
sudo apt-get install -y -qq --no-install-recommends clang musl-dev jq socat curl >/dev/null

for spec in "$@"; do
  name=${spec%@*}
  version=${spec#*@}
  if ! cargo install --list | grep -qx "$name v$version:"; then
    # A warning-free build is the project's rule, not its dependencies'.
    env -u RUSTFLAGS -u RUSTC_WRAPPER cargo install --locked "$name" --version "$version"
  fi
done
echo "${CARGO_HOME:-$HOME/.cargo}/bin" >> "${GITHUB_PATH:-/dev/null}"
