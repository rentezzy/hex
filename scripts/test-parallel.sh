#!/usr/bin/env bash
# Everything scripts/test.sh runs on macOS, with the independent parts side by
# side: Blood test shards, lint, and the native sanitizer suites.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/lib.sh"
DB="${BLOOD_DB:-$ROOT/.blood/store}"
SHARDS="${HEX_TEST_SHARDS:-3}"
[ -x "$BLOOD" ] || { echo "test-parallel.sh: run ./scripts/bootstrap.sh first" >&2; exit 1; }
LOGS="$(mktemp -d)"
STORES="$ROOT/.blood/test-stores.$$"
trap 'rm -rf "$LOGS" "$STORES"' EXIT

OVER="$(find cmd src libs tools -name '*.blood' -exec wc -l {} \; | awk '$1 > 800 { print $2 " has " $1 " lines (max 800)" }')"
[ -z "$OVER" ] || { echo "$OVER" >&2; exit 1; }
if command -v color-lint >/dev/null; then
  color-lint audit "$ROOT/src" --allow 0
fi

# One store load first, so the shards share it instead of racing to create it.
[ -d "$DB" ] || "$BLOOD" --db "$DB" --store-branch main load "$ROOT"

{
  printf '%s\n' pkg/ui/text_field_tests.blood
  git ls-files ':(glob)cmd/**/*_tests.blood' ':(glob)src/**/*_tests.blood' ':(glob)libs/**/*_tests.blood'
  grep -rl --include='*.blood' '^test "' cmd/ src/ libs/hex_dsp/ libs/hex_asr/ libs/hex_net/ libs/hex_host/ \
    tools/bench_ledger/ tools/hot_dev/ tools/hud_bench/ tools/icon/ vendor/release/ || true
} | sort -u > "$LOGS/all"
grep '^src/' "$LOGS/all" | awk -v n="$SHARDS" -v d="$LOGS" '{ print > (d "/files-src" (NR % n)) }'
grep -v '^src/' "$LOGS/all" > "$LOGS/files-rest"

NAMES=()
PIDS=()
start() {
  local name="$1"
  shift
  (
    t0="$(hex_now_ms)"
    rc=0
    "$@" > "$LOGS/$name.log" 2>&1 || rc=$?
    echo "$name: exit $rc in $(( ($(hex_now_ms) - t0) / 1000 )) s"
    exit "$rc"
  ) &
  NAMES+=("$name")
  PIDS+=("$!")
}
# A store runs one test command at a time, so each shard gets an APFS clone.
blood_tests() {
  local files=() store="$STORES/${1##*/}"
  while IFS= read -r f; do files+=("$f"); done < "$1"
  "$BLOOD" --db "$store" test "${files[@]}"
}
lint() {
  local out
  out="$("$BLOOD" --db "$DB" --store-branch main lint cmd/ src/ libs/hex_dsp/ libs/hex_asr/ libs/hex_net/ libs/hex_host/ \
    tools/bench_ledger/ tools/hot_dev/ tools/hud_bench/ tools/icon/ 2>&1)" || { printf '%s\n' "$out"; return 1; }
  printf '%s\n' "$out"
  [[ "$out" == *"ok: 0 lint findings"* ]]
}

mkdir -p "$STORES"
for f in "$LOGS"/files-*; do cp -cR "$DB" "$STORES/${f##*/}"; done
for f in "$LOGS"/files-*; do start "${f##*/files-}" blood_tests "$f"; done
start lint lint
start native make -s -j2 -f libs/hex_host/mac/tests/Makefile test

FAILED=0
for i in "${!PIDS[@]}"; do
  if ! wait "${PIDS[$i]}"; then
    FAILED=1
    echo "--- ${NAMES[$i]} failed" >&2
    tail -n 60 "$LOGS/${NAMES[$i]}.log" >&2
  fi
done
grep -hE '^ok listed=|^ok: 0 lint' "$LOGS"/*.log || true
exit "$FAILED"
