#!/usr/bin/env bash
# Runs scripts/check.sh in the foreground of this process, so a background launch of this wrapper
# finishes only when the check has. It prints the check's output and then its RESULT line last.
# When check.sh wrote no RESULT line (it was killed, or the shell went away), it prints a failing
# RESULT line that says so. Exit code is check.sh's, or 1 when no RESULT line was written and check.sh
# still exited 0.
#
# Usage: scripts/run-check-bg.sh [check.sh flags]     e.g. scripts/run-check-bg.sh --ui-only
# The full output is also kept in target/check-logs/check-bg.log.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

for arg in "$@"; do
  case "$arg" in
    -h|--help) exec bash "$ROOT/scripts/check.sh" "$@" ;;
  esac
done

LOG_DIR="$ROOT/target/check-logs"
mkdir -p "$LOG_DIR"
LOG="$LOG_DIR/check-bg.log"

# Ctrl-C reaches this wrapper and check.sh together. check.sh writes its own RESULT line, so the
# wrapper only needs to survive long enough to print it.
trap ':' INT TERM HUP

rc=0
bash "$ROOT/scripts/check.sh" "$@" >"$LOG" 2>&1 || rc=$?

grep -v '^RESULT: ' "$LOG" || true
result=$(grep '^RESULT: ' "$LOG" | tail -n 1 || true)
if [ -z "$result" ]; then
  result="RESULT: FAIL (no RESULT line: check.sh was killed or stopped before it finished, exit $rc)"
  [ "$rc" -eq 0 ] && rc=1
fi
echo "$result"
exit "$rc"
