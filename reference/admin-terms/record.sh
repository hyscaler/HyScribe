#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records reference/admin-terms/golden.sh on a build machine, in RAM, with
# containers, network and ports of its own, and copies the golden file back:
#   record.sh <machine> <worktree> <slot> [copy to]
set -euo pipefail
H=$1
T=$2
S=$3
OUT=${4:-$T/crates/hyscribe-http/tests/golden/extension-terms.tsv}
R=/dev/shm/hyscribe-tmp/$(basename "$T")-golden
K="-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=30"
ssh $K nte_101@"$H" "mkdir -p $R"
rsync -e "ssh $K" -a --delete --exclude=/target --exclude=/.claude --exclude=/repos --exclude=.env --exclude=/.gate "$T/" "nte_101@$H:$R/"
ssh $K nte_101@"$H" "export DOCKER_HOST=unix:///run/user/\$(id -u)/docker.sock; cd $R && mkdir -p target && ln -sfn /dev/shm/hyscribe-fixtures-\$(id -un) target/fixtures && export TMPDIR=$R/tmp && mkdir -p \$TMPDIR && export HYSCRIBE_DB_CONTAINER=hs-gold-$S-db HYSCRIBE_REF_NETWORK=hs-gold-$S HYSCRIBE_DB_PORT=2${S}01 HYSCRIBE_PHP_CONTAINER=hs-gold-$S-php HYSCRIBE_PHP_PORT=2${S}02 HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 && reference/default-install/db.sh down >/dev/null 2>&1; reference/default-install/db.sh up >/dev/null && reference/default-install/php.sh up && { reference/admin-terms/golden.sh; rc=\$?; } ; reference/default-install/php.sh down; reference/default-install/db.sh down >/dev/null 2>&1; exit \${rc:-1}"
rsync -e "ssh $K" -a "nte_101@$H:$R/crates/hyscribe-http/tests/golden/extension-terms.tsv" "$OUT"
ssh $K nte_101@"$H" "rm -rf $R"
echo done
