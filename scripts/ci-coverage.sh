#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The coverage gate split across CI jobs (docs/TESTING.md):
#   scripts/ci-coverage.sh shard <k> <n>        run shard k of n, keep its profiles
#   scripts/ci-coverage.sh merge <n> <folder>   check the n shards, report, gate
# Every job builds the whole workspace the way `cargo llvm-cov --workspace`
# does, so the instrumented binaries are the same in each, and runs the
# tests whose names fall in its share: the sorted, unique test names of the
# workspace, dealt out round robin. A name in two crates runs in the same
# shard for both. The profiles are raw and kept (--no-report); `merge` puts
# every shard's beside each other, so a function is covered when any shard
# covers it, and reports once with the single run's gate.
set -euo pipefail

ignore='/tests/'
profraw=target/llvm-cov-target
stage=target/coverage-shard

# The sorted unique names of every test in the workspace. Building here
# also leaves the instrumented binaries in place for the run or the report.
list_tests() {
  cargo llvm-cov clean --workspace >&2
  cargo llvm-cov --no-report --workspace -- --list | sed -n 's/: test$//p' | LC_ALL=C sort -u
  # Listing runs the binaries: their empty profiles are no coverage.
  mkdir -p "$profraw"
  find "$profraw" -name '*.profraw' -delete >&2
}

members() {
  cargo metadata --no-deps --format-version 1 | jq -r '[.packages[].name] | sort | join(" ")'
}

field() {
  sed -n "s/^$2=//p" "$1"
}

shard() {
  local k=${1:?shard} n=${2:?shards} names mine=() i
  mapfile -t names < <(list_tests)
  test "${#names[@]}" -gt 0
  for i in "${!names[@]}"; do
    if [ $((i % n + 1)) -eq "$k" ]; then mine+=("${names[$i]}"); fi
  done
  echo "shard $k of $n: ${#mine[@]} of ${#names[@]} tests"
  test "${#mine[@]}" -gt 0
  cargo llvm-cov --no-report --workspace -- --exact "${mine[@]}"

  rm -rf "$stage"
  mkdir -p "$stage"
  while IFS= read -r file; do
    cp "$file" "$stage/s$k-$(basename "$file")"
  done < <(find "$profraw" -name '*.profraw')
  test -n "$(ls -A "$stage")"
  {
    echo "shard=$k"
    echo "shards=$n"
    echo "total=${#names[@]}"
    echo "selected=${#mine[@]}"
    echo "members=$(members)"
  } > "$stage/manifest"
}

merge() {
  local n=${1:?shards} folder=${2:?folder} names total want selected=0 k manifest
  mapfile -t names < <(list_tests)
  total=${#names[@]}
  want=$(members)
  for k in $(seq 1 "$n"); do
    manifest="$folder/coverage-profraw-$k/manifest"
    test -f "$manifest" || { echo "shard $k left no manifest" >&2; exit 1; }
    test "$(field "$manifest" shard)" = "$k"
    test "$(field "$manifest" shards)" = "$n"
    # The same tests, built the same way, in every shard and here.
    test "$(field "$manifest" total)" = "$total"
    # Every workspace crate was part of the build that ran the shard.
    test "$(field "$manifest" members)" = "$want"
    test -n "$(find "$folder/coverage-profraw-$k" -name '*.profraw' -print -quit)"
    selected=$((selected + $(field "$manifest" selected)))
  done
  # The shares add up to every test, so none was left out.
  test "$selected" -eq "$total" || { echo "shards ran $selected of $total tests" >&2; exit 1; }
  echo "$n shards ran all $total tests of: $want"

  mkdir -p "$profraw"
  find "$folder" -name '*.profraw' -exec cp {} "$profraw"/ \;
  cargo llvm-cov report --ignore-filename-regex "$ignore" --summary-only
  if ! cargo llvm-cov report --ignore-filename-regex "$ignore" \
    --fail-under-lines 100 --fail-under-regions 100 \
    --lcov --output-path target/lcov.info; then
    missed
    exit 1
  fi
}

# Where no test came: each function's regions that even its best copy left
# out, as the summary counts a generic function by its best copy.
missed() {
  cargo llvm-cov report --ignore-filename-regex "$ignore" --json \
    --output-path target/coverage.json
  python3 - target/coverage.json <<'PYTHON'
import json, sys
report = json.load(open(sys.argv[1]))["data"][0]
short = {f["filename"] for f in report["files"] if f["summary"]["regions"]["notcovered"]}
best = {}
for function in report["functions"]:
    # A region: line, column, end line, end column, count, file, expansion, kind.
    code = [r for r in function["regions"] if r[5] == 0 and r[7] == 0]
    if not code or function["filenames"][0] not in short:
        continue
    key = (function["filenames"][0], *min((r[0], r[1]) for r in code))
    left = [f"{r[0]}:{r[1]}" for r in code if r[4] == 0]
    if key not in best or len(left) < len(best[key]):
        best[key] = left
for (name, line, _), left in sorted(best.items()):
    if left:
        print(f"no test reaches {name}, in the function at line {line}:", *left)
PYTHON
}

case "${1:-}" in
  shard) shift; shard "$@" ;;
  merge) shift; merge "$@" ;;
  *) echo "usage: $0 shard <k> <n> | merge <n> <folder>" >&2; exit 2 ;;
esac
