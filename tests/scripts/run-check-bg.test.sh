#!/usr/bin/env bash
# Tests for scripts/run-check-bg.sh and the RESULT line that scripts/check.sh always ends with.
# Every case copies check.sh, run-check-bg.sh, check-trailers.sh and run-script-tests.sh into a temporary repo on main
# and puts fake cargo and npm first on PATH. No real build or test runs, and the e2e slot is not used.
# The fake tools fail, interrupt or kill their caller as FAKE_FAIL, FAKE_INTERRUPT or FAKE_KILL ask.
# Usage: bash tests/scripts/run-check-bg.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SRC="$HERE/../../scripts"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

ROOT="$TMP/root"
mkdir -p "$ROOT/scripts" "$ROOT/tests/scripts" "$TMP/bin"
cp "$SRC/check.sh" "$SRC/run-check-bg.sh" "$SRC/check-trailers.sh" "$SRC/run-script-tests.sh" "$ROOT/scripts/"
# One passing suite, so the shell-test step has a suite to run (the real suites are not part of this fake repo).
printf '#!/usr/bin/env bash\nexit 0\n' > "$ROOT/tests/scripts/fake.test.sh"
git -C "$ROOT" init -q
git -C "$ROOT" symbolic-ref HEAD refs/heads/main

# Fake cargo and npm. Each prints its arguments, then behaves as the environment asks.
for tool in cargo npm; do
  cat >"$TMP/bin/$tool" <<'SHIM'
#!/usr/bin/env bash
echo "fake: $(basename "$0") $*"
if [ -n "${FAKE_FAIL:-}" ] && [[ "$*" == *"$FAKE_FAIL"* ]]; then exit 1; fi
if [ -n "${FAKE_INTERRUPT:-}" ] && [[ "$*" == *"$FAKE_INTERRUPT"* ]]; then kill -INT "$PPID"; exit 0; fi
if [ -n "${FAKE_KILL:-}" ] && [[ "$*" == *"$FAKE_KILL"* ]]; then kill -KILL "$PPID"; exit 0; fi
exit 0
SHIM
  chmod +x "$TMP/bin/$tool"
done

PASS=0
FAILS=0
OUT=""
RC=0

pass() { PASS=$((PASS + 1)); }
fail() {
  FAILS=$((FAILS + 1))
  echo "FAIL: $1"
  echo "      rc=$RC"
  echo "      output:"
  printf '%s\n' "$OUT" | sed 's/^/        | /'
}

# A background job (a suite run from a background check) starts with SIGINT ignored, so the wrapper could
# never see the interrupt. GNU env resets it to the default for the wrapper and its children, as a terminal would.
SIGNAL_RESET=()
if env --default-signal=INT true 2>/dev/null; then
  SIGNAL_RESET=(env --default-signal=INT)
fi

# run_bg [args] : runs the wrapper inside the temporary repo, with the current FAKE_* variables.
run_bg() {
  OUT=$(cd "$ROOT" && PATH="$TMP/bin:$PATH" ${SIGNAL_RESET[@]+"${SIGNAL_RESET[@]}"} bash scripts/run-check-bg.sh "$@" 2>"$TMP/stderr")
  RC=$?
}

last_line() { printf '%s\n' "$OUT" | tail -n 1; }
result_count() { printf '%s\n' "$OUT" | grep -c '^RESULT: ' || true; }

expect_rc() { if [ "$RC" -eq "$2" ]; then pass; else fail "$1 (expected exit $2)"; fi; }
expect_last() { if [ "$(last_line)" = "$2" ]; then pass; else fail "$1 (last line should be: $2)"; fi; }
expect_one_result() { if [ "$(result_count)" -eq 1 ]; then pass; else fail "$1 (expected exactly one RESULT line)"; fi; }

# 1. Every step passes: exit 0, and the RESULT line is last and the only one.
run_bg --ui-only
expect_rc "all steps pass: exit" 0
expect_last "all steps pass: RESULT line last and names the scope" "RESULT: PASS [ui only, no e2e]"
expect_one_result "all steps pass: one RESULT line"

# 2. A step fails: exit 1, and the RESULT line names the failed step.
FAKE_FAIL="test:ui" run_bg --ui-only
expect_rc "failing step: exit" 1
expect_last "failing step: RESULT names the step" "RESULT: FAIL (npm run test:ui) [ui only, no e2e]"
expect_one_result "failing step: one RESULT line"
FAKE_FAIL="check:test-types" run_bg --ui-only
expect_last "test type errors: RESULT names the step" "RESULT: FAIL (npm run check:test-types) [ui only, no e2e]"

# 3. Early failure: --fail-fast stops after the first failing step and the RESULT line says so.
FAKE_FAIL="fmt" run_bg --rust-only --fail-fast
expect_rc "fail-fast: exit" 1
expect_last "fail-fast: RESULT names the first failing step" "RESULT: FAIL (cargo fmt --check) [rust only, no e2e]"
expect_one_result "fail-fast: one RESULT line"

# 4. Early failure before any step: an unknown argument still ends with a RESULT line.
run_bg --no-such-flag
expect_rc "bad argument: exit" 2
expect_last "bad argument: RESULT says it exited early" "RESULT: FAIL (exited early)"
expect_one_result "bad argument: one RESULT line"

# 5. Interrupt during a step: the RESULT line says interrupted, once.
FAKE_INTERRUPT="clippy" run_bg --rust-only
expect_rc "interrupt: exit" 130
expect_last "interrupt: RESULT says interrupted" "RESULT: FAIL (interrupted) [rust only, no e2e]"
expect_one_result "interrupt: one RESULT line"

# 6. check.sh dies without writing its RESULT line: the wrapper still prints a failing RESULT last.
FAKE_KILL="clippy" run_bg --rust-only
if [ "$RC" -ne 0 ]; then pass; else fail "killed check: wrapper exit should be non-zero"; fi
if [[ "$(last_line)" == "RESULT: FAIL (no RESULT line"* ]]; then pass; else fail "killed check: RESULT says no RESULT line"; fi
expect_one_result "killed check: one RESULT line"

# 7. The scope says which e2e ran.
run_bg
expect_last "no flags: scope" "RESULT: PASS [all, no e2e]"
run_bg --e2e
expect_last "--e2e: scope" "RESULT: PASS [all, full e2e]"
run_bg --ui-only --e2e-affected
expect_last "--e2e-affected: scope" "RESULT: PASS [ui only, affected e2e]"

# 8. --rust-only runs no e2e, so asking for both is refused rather than passing without it.
for flag in --e2e --e2e-affected; do
  run_bg --rust-only "$flag"
  expect_rc "--rust-only $flag: exit" 2
  expect_last "--rust-only $flag: refused" "RESULT: FAIL (exited early)"
done

# 9. --help prints usage and is not a check run, so it ends without a RESULT line.
OUT=$(cd "$ROOT" && bash scripts/check.sh --help 2>/dev/null)
RC=$?
expect_rc "help: exit" 0
if [ "$(result_count)" -eq 0 ]; then pass; else fail "help: no RESULT line expected"; fi

echo "run-check-bg tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
