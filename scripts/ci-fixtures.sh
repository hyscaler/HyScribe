#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Puts the Theme Test Data fixture the goldens were recorded on into
# target/fixtures/theme-test-data (reference/default-install/db.sh and the
# tests read it there):
#   FIXTURES_KEY=<deploy key> scripts/ci-fixtures.sh
# The data has no licence, so it is never in this repository: a tarball of it
# lives in a private repository of the organisation, read with a read only
# deploy key held as the secret HYSCRIBE_FIXTURES_KEY. A rebuilt fixture
# differs in its install dates, so the goldens' hashes need this one
# (reference/theme-test-data/build.sh makes a new one). The tarball is
# checked against the checksum below before it is unpacked.
set -euo pipefail

repo=git@github.com:hyscaler/HyScribe-ci-fixtures.git
archive=theme-test-data-7.1.3.tar.gz
sha256=438bb7bcd1b4d2e5a1b85bbe46bd51240358ba005f528c2c194cb6ecfadf21b5

: "${FIXTURES_KEY:?the deploy key of the fixtures repository}"
root="$(cd "$(dirname "$0")/.." && pwd)"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

umask 077
printf '%s\n' "$FIXTURES_KEY" > "$work/key"
GIT_SSH_COMMAND="ssh -i $work/key -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=$work/known_hosts" \
  git clone --quiet --depth 1 "$repo" "$work/fixtures"
echo "$sha256  $work/fixtures/$archive" | sha256sum -c --quiet -
mkdir -p "$root/target/fixtures"
tar -xzf "$work/fixtures/$archive" -C "$root/target/fixtures"
test -f "$root/target/fixtures/theme-test-data/7.1.3/database.sql"
