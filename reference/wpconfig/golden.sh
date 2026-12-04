#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP and WordPress make of the wp-config.php corpus, as the
# oracle for hyscribe-config's reader:
#   crates/hyscribe-config/tests/golden/wp-config/<name>.tsv  (eval.php)
#   crates/hyscribe-config/tests/golden/db-host.tsv           (db-host.php)
# Needs docker (or podman with DOCKER=podman) and network access.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
CLI_IMAGE="${CLI_IMAGE:-wordpress:cli-php8.4}"
WP_VERSION="${WP_VERSION:-7.1.5}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

# Rootless Docker maps the container's root to the caller, so it runs as root
# there (WP-CLI allowed to) and writes files the caller owns; rootful Docker
# runs it as the caller.
AS_USER=(--user "$(id -u):$(id -g)")
if "$DOCKER" info --format '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless; then AS_USER=(--user 0:0); fi
"$DOCKER" run --rm ${AS_USER[@]+"${AS_USER[@]}"} -e HOME=/tmp -e WP_CLI_ALLOW_ROOT=1 -v "$ROOT:/repo" "$CLI_IMAGE" sh -euc "
  cd /tmp
  php -d memory_limit=1G /usr/local/bin/wp core download --version=$WP_VERSION --path=/tmp/wp --quiet
  out=/repo/crates/hyscribe-config/tests/golden
  mkdir -p \$out/wp-config
  for file in /repo/crates/hyscribe-config/tests/corpus/wp-config/*.php; do
    name=\$(basename \$file .php)
    php /repo/reference/wpconfig/eval.php \$file > \$out/wp-config/\$name.tsv
  done
  php /repo/reference/wpconfig/db-host.php /tmp/wp < /repo/reference/wpconfig/db-hosts.txt > \$out/db-host.tsv
"
echo "wrote $ROOT/crates/hyscribe-config/tests/golden"
