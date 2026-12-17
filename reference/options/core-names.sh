#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Lists the option names the oracle's WordPress reads or writes by a literal
# name, lowercased as option names compare, into crates/hyscribe-ext/src/grants/core-options.txt, one per line:
# the arguments of get_option(), update_option(), add_option(),
# delete_option() and their site and network forms, the second argument of
# register_setting(), and the keys of populate_options()'s defaults. A
# prefix grant of [capabilities] options may match none of them (H40).
# The names WordPress builds at run time are built-names.php's.
# Needs only the image: no database, nothing written but the list.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
IMAGE="${WORDPRESS_IMAGE:-wordpress:7.2-php8.4-apache}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-ext/src/grants/core-options.txt"
"$DOCKER" run --rm "$IMAGE" sh -c '
  cd /usr/src/wordpress
  grep -rhoE --include=*.php "(get|update|add|delete)_(site_|network_)?option\( *.[A-Za-z0-9_.-]+.|register_setting\( *.[A-Za-z0-9_.-]+.,\s*.[A-Za-z0-9_.-]+." . \
    | sed -E "s/.*[(,] *.([A-Za-z0-9_.-]+).\$/\1/"
  sed -n "/^function populate_options/,/^}/p" wp-admin/includes/schema.php \
    | grep -oE "^\s+.[A-Za-z_0-9-]+.\s+=>" | sed -E "s/^\s+.([A-Za-z_0-9-]+).\s+=>/\1/"
' | tr A-Z a-z | grep -E '^[a-z_][a-z0-9_.-]*$' | sort -u > "$OUT"
wc -l "$OUT"
