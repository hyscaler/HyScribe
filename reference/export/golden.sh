#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records Tools > Export from the PHP WordPress oracle
# (reference/default-install/php.sh up, over a fresh db.sh up with the Theme
# Test Data fixture, answering as http://127.0.0.1:8081 through
# HYSCRIBE_PHP_HOME): the post IDs each filtered download holds, in file
# order, and the language the file names for a site and a user locale, into
# crates/hyscribe-http/tests/golden/export.tsv, and the files of `all`,
# `posts` and `pages` into crates/hyscribe-http/tests/golden/export/. Only
# reads.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
GOLDEN="$ROOT/crates/hyscribe-http/tests/golden"
PHP="$ROOT/reference/export/golden.php"

CASES="$ROOT/reference/export/cases.list"

run() {
  local database="$1"
  shift
  "$DOCKER" exec -i -e "WORDPRESS_DB_NAME=$database" "$NAME" php /dev/stdin "$@" < "$PHP"
}

mkdir -p "$GOLDEN/export"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
for database in wordpress wordpress_ttd; do
  case "$database" in wordpress) short=default ;; *) short=ttd ;; esac
  while read -r kind state query; do
    case "$kind" in '' | '#'*) continue ;; esac
    [ "$state" = - ] && state=
    [ "$kind$database" = languagewordpress_ttd ] && continue
    answer="$(run "$database" "$kind" "$query" "$state")"
    printf '%s\t%s\t%s\t%s\t%s\n' "$kind" "$database" "$query" "$state" "$answer" >> "$tmp"
  done < "$CASES"
  for content in all post page; do
    argument="content=$content"
    [ "$content" = post ] && argument=content=posts
    [ "$content" = page ] && argument=content=pages
    run "$database" xml "$argument" > "$GOLDEN/export/$short-$content.xml"
  done
done
mv "$tmp" "$GOLDEN/export.tsv"
trap - EXIT
wc -l "$GOLDEN/export.tsv"
