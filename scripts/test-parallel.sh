#!/usr/bin/env bash
# Everything scripts/test.sh runs on macOS, with the independent parts side by
# side: Blood tests, lint, dead code, and the native sanitizer suites.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/lib.sh"
[ -x "$BLOOD" ] || { echo "test-parallel.sh: run ./scripts/bootstrap.sh first" >&2; exit 1; }
LOGS="$(mktemp -d)"
trap 'rm -rf "$LOGS"' EXIT

"$BLOOD" run tools/repo_lint.blood
if command -v color-lint >/dev/null; then
  color-lint audit "$ROOT/src" --allow 0
fi
mkdir -p "$ROOT/.build"
"$BLOOD" build hex.dsp.c --emit cdylib -o "$ROOT/.build/libhex_dsp.dylib"

LIBS=(libs/hex/dsp/ libs/hex/asr/ libs/hex/core/ libs/hex/mobile/ libs/hex/net/ libs/hex/host/)
TOOLS=(tools/bench_ledger/ tools/declick/ tools/dsp_bench/ tools/hot_dev/ tools/hud_bench/ tools/icon/)
TESTS=()
while IFS= read -r f; do TESTS+=("$f"); done < <({
  printf '%s\n' pkg/ui/field/field_tests.blood
  git ls-files ':(glob)cmd/**/*_tests.blood' ':(glob)src/**/*_tests.blood' ':(glob)libs/hex/**/*_tests.blood'
  grep -rl --include='*.blood' '^test "' cmd/ src/ "${LIBS[@]}" "${TOOLS[@]}" vendor/release/ || true
} | sort -u)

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
lint() {
  local out
  out="$("$BLOOD" lint cmd/ src/ "${LIBS[@]}" "${TOOLS[@]}" 2>&1)" || { printf '%s\n' "$out"; return 1; }
  printf '%s\n' "$out"
  [[ "$out" == *"ok: 0 lint findings"* ]]
}
dead() {
  local out
  out="$("$BLOOD" lint --dead --entry hex_cmd.main cmd/ src/ "${LIBS[@]}" 2>&1)" || { printf '%s\n' "$out"; return 1; }
  [[ "$out" == *"dead: none"* ]] && echo "ok: 0 dead definitions" || { printf '%s\n' "$out"; return 1; }
}

start blood "$BLOOD" test "${TESTS[@]}"
start lint lint
start dead dead
start native make -s -j4 -f libs/hex/host/mac/tests/Makefile test

FAILED=0
for i in "${!PIDS[@]}"; do
  if ! wait "${PIDS[$i]}"; then
    FAILED=1
    echo "--- ${NAMES[$i]} failed" >&2
    tail -n 60 "$LOGS/${NAMES[$i]}.log" >&2
  fi
done
grep -hE '^ok listed=|^ok: 0 ' "$LOGS"/*.log || true
exit "$FAILED"
