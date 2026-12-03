#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The test suite over MySQL 8.4 split across CI jobs (docs/TESTING.md):
#   scripts/ci-mysql.sh <k> <n>    run shard k of n
# As the coverage shards do (scripts/ci-coverage.sh), every job builds the
# whole workspace and runs the tests whose names fall in its share: the
# sorted, unique test names of the workspace, dealt out round robin, less
# the tests of reference/default-install/mysql-skip.list (goldens recorded
# over MariaDB whose ties MySQL orders its own way). A name in two crates
# runs in the same shard for both.
set -euo pipefail

k=${1:?shard}
n=${2:?shards}

declare -A skip=()
while read -r test; do
  case $test in '' | '#'*) ;; *) skip[$test]=1 ;; esac
done < reference/default-install/mysql-skip.list

mapfile -t names < <(cargo test --workspace -- --list | sed -n 's/: test$//p' | LC_ALL=C sort -u)
test "${#names[@]}" -gt 0

mine=()
skipped=0
for i in "${!names[@]}"; do
  if [ -n "${skip[${names[$i]}]:-}" ]; then
    skipped=$((skipped + 1))
  elif [ $((i % n + 1)) -eq "$k" ]; then
    mine+=("${names[$i]}")
  fi
done
echo "mysql shard $k of $n: ${#mine[@]} of ${#names[@]} tests (${skipped} in mysql-skip.list)"
# A name in the skip list that no longer names a test is a stale entry.
declare -A known=()
for name in "${names[@]}"; do known[$name]=1; done
for test in "${!skip[@]}"; do
  [ -n "${known[$test]:-}" ] || { echo "mysql-skip.list names no test: $test" >&2; exit 1; }
done
test "${#mine[@]}" -gt 0
cargo test --workspace -- --exact "${mine[@]}"
