#!/usr/bin/env bash
# Runs every check this repo relies on and prints one summary line per step with its timing.
# Run it before reporting a task done. It runs from the repo root whatever the current directory is.
#
# Usage:
#   scripts/check.sh               run all steps and report every failure (the default)
#   scripts/check.sh --fail-fast   stop after the first failing step; later steps show as skipped
#   scripts/check.sh --rust-only   only cargo fmt --check, clippy and cargo test --workspace (plus the trailer and script steps).
#                                  Cannot be combined with --ui-only, --e2e or --e2e-affected.
#   scripts/check.sh --ui-only     only the npm steps and the production-probe check (plus the trailer and script steps)
#   scripts/check.sh --e2e         also run the end-to-end suite (npm run e2e) after the other steps.
#                                  Off by default: it builds the debug app and drives it for about a minute.
#   scripts/check.sh --e2e-affected  like --e2e, but runs only the e2e files the changed paths need (npm run e2e -- --affected).
#                                  Unknown paths run the whole suite. The full --e2e stays the gate. Ignored when --e2e is also given.
#
# Steps: cargo fmt --check, cargo clippy -D warnings, cargo test --workspace, npm run check:versions, npm run check:network,
# npm run check:test-types (the test code and the vite and Playwright configs, which npm run build does not type-check),
# npm run test:ui, npm run test:installer, npm run test:e2e-lib, npm run build, and a check that the production bundle has no
# end-to-end probe, scripts/check-trailers.sh (every commit since $INTEGRATION or main carries the Sonnet 5.6 trailer), and
# scripts/run-script-tests.sh (every tests/scripts/*.test.sh passes; this step runs under --rust-only and --ui-only too). --e2e adds npm run e2e, and --e2e-affected adds npm run e2e -- --affected. Each step's full output goes to target/check-logs/ and the last
# lines of a failing step are printed. Exit code is 0 only when every run step passed.
set -euo pipefail

# Every check run ends with exactly one RESULT line: "RESULT: PASS", or "RESULT: FAIL (...)" naming the
# failed steps, "interrupted", or "exited early". Once the flags are accepted it ends with the scope that ran,
# such as "[all, no e2e]", "[rust only, no e2e]" or "[ui only, full e2e]". A caller reads only that line to tell a finished check
# from one still running or one that died (no RESULT line at all). Written by an EXIT trap, so it also
# appears on early failure and on Ctrl-C. --help is not a run and prints no RESULT line.
PASSED=0
FAILED=()
SKIPPED=()
RESULT_DONE=0
INTERRUPTED=0
SCOPE=""
on_exit() {
  local rc=$?
  trap - EXIT
  if [[ $RESULT_DONE -eq 0 ]]; then
    if [[ $rc -eq 0 && ${#FAILED[@]} -eq 0 ]]; then
      echo "RESULT: PASS$SCOPE"
    else
      local why
      if [[ $INTERRUPTED -eq 1 ]]; then
        why="interrupted"
      elif [[ ${#FAILED[@]} -gt 0 ]]; then
        why=$(IFS=', '; echo "${FAILED[*]}")
      else
        why="exited early"
      fi
      echo "RESULT: FAIL ($why)$SCOPE"
    fi
  fi
  exit "$rc"
}
trap on_exit EXIT
trap 'INTERRUPTED=1; exit 130' INT TERM HUP

FAIL_FAST=0
RUST_ONLY=0
UI_ONLY=0
E2E=0
E2E_AFFECTED=0
for arg in "$@"; do
  case "$arg" in
    --fail-fast) FAIL_FAST=1 ;;
    --rust-only) RUST_ONLY=1 ;;
    --ui-only) UI_ONLY=1 ;;
    --e2e) E2E=1 ;;
    --e2e-affected) E2E_AFFECTED=1 ;;
    -h|--help) RESULT_DONE=1; awk 'NR > 1 && /^#/' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "check.sh: unknown argument: $arg (try --help)" >&2; exit 2 ;;
  esac
done
if [[ $RUST_ONLY -eq 1 && $UI_ONLY -eq 1 ]]; then
  echo "check.sh: --rust-only and --ui-only cannot be combined" >&2
  exit 2
fi
if [[ $RUST_ONLY -eq 1 && ( $E2E -eq 1 || $E2E_AFFECTED -eq 1 ) ]]; then
  echo "check.sh: --rust-only runs no e2e, so it cannot be combined with --e2e or --e2e-affected" >&2
  exit 2
fi
scope="all"
if [[ $RUST_ONLY -eq 1 ]]; then scope="rust only"; fi
if [[ $UI_ONLY -eq 1 ]]; then scope="ui only"; fi
e2e_scope="no e2e"
if [[ $E2E_AFFECTED -eq 1 ]]; then e2e_scope="affected e2e"; fi
if [[ $E2E -eq 1 ]]; then e2e_scope="full e2e"; fi
SCOPE=" [$scope, $e2e_scope]"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
LOG_DIR="$ROOT/target/check-logs"
mkdir -p "$LOG_DIR"

STOP=0
STEP_NO=0

# step <rust|ui|any> <label> <command...>  (any runs under both --rust-only and --ui-only)
step() {
  local group="$1" label="$2"
  shift 2
  if [[ ( "$group" == rust && $UI_ONLY -eq 1 ) || ( "$group" == ui && $RUST_ONLY -eq 1 ) ]]; then
    return 0
  fi
  if [[ $STOP -eq 1 ]]; then
    SKIPPED+=("$label")
    return 0
  fi
  STEP_NO=$((STEP_NO + 1))
  local log="$LOG_DIR/step-$STEP_NO.log"
  local start end rc=0 ms
  start=$(date +%s%N)
  "$@" >"$log" 2>&1 || rc=$?
  end=$(date +%s%N)
  ms=$(( (end - start) / 1000000 ))
  if [[ $rc -eq 0 ]]; then
    PASSED=$((PASSED + 1))
    printf '[PASS] %-24s %7d ms\n' "$label" "$ms"
  else
    FAILED+=("$label")
    printf '[FAIL] %-24s %7d ms  exit %d, full log: %s\n' "$label" "$ms" "$rc" "$log"
    tail -n 25 "$log" | sed 's/^/        | /'
    if [[ $FAIL_FAST -eq 1 ]]; then
      STOP=1
    fi
  fi
}

step rust "cargo fmt --check" cargo fmt --all -- --check
step rust "cargo clippy -D warnings" cargo clippy --workspace --all-targets -- -D warnings
step rust "cargo test" cargo test --workspace
step ui "npm run check:versions" npm run check:versions
step ui "npm run check:network" npm run check:network
step ui "npm run check:test-types" npm run check:test-types
step ui "npm run test:ui" npm run test:ui
step ui "npm run test:installer" npm run test:installer
step ui "npm run test:e2e-lib" npm run test:e2e-lib
step ui "npm run build" npm run build
step ui "production has no e2e probe" bash -c '! grep -l "__e2e" dist/assets/*.js'
step any "commit trailers" bash scripts/check-trailers.sh
step any "shell script tests" bash scripts/run-script-tests.sh
if [[ $E2E -eq 1 ]]; then
  # Builds the e2e frontend into dist/ and the debug app, so run it after the production build above.
  step ui "npm run e2e" npm run e2e
elif [[ $E2E_AFFECTED -eq 1 ]]; then
  step ui "npm run e2e -- --affected" npm run e2e -- --affected
fi

echo
summary="$PASSED passed, ${#FAILED[@]} failed, ${#SKIPPED[@]} skipped"
echo "check.sh: $summary"
if [[ ${#FAILED[@]} -gt 0 ]]; then
  echo "check.sh: failed: ${FAILED[*]}"
  exit 1
fi
if [[ ${#SKIPPED[@]} -gt 0 ]]; then
  echo "check.sh: skipped after the first failure: ${SKIPPED[*]}"
fi
exit 0
