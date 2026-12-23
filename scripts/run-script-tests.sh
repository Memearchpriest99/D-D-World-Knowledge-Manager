#!/usr/bin/env bash
# Runs every tests/scripts/*.test.sh and exits 1 when any of them fails. This is the gate step that puts the
# shell tests in scripts/check.sh. Each suite runs on its own; a failing suite does not stop the rest.
# Usage: scripts/run-script-tests.sh
#   SCRIPT_TESTS_DIR overrides the folder (the tests use this). No suite in the folder is a failure.
# Output: "PASS <suite>" or "FAIL <suite>" per suite, then a summary line naming the failed suites.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dir=${SCRIPT_TESTS_DIR:-$ROOT/tests/scripts}

ran=0
failed=()
for suite in "$dir"/*.test.sh; do
  [ -e "$suite" ] || continue
  ran=$((ran + 1))
  name=$(basename "$suite")
  if bash "$suite"; then
    echo "PASS $name"
  else
    echo "FAIL $name"
    failed+=("$name")
  fi
done

if [ "$ran" -eq 0 ]; then
  echo "script tests: no suites in $dir"
  exit 1
fi
if [ "${#failed[@]}" -gt 0 ]; then
  echo "script tests: $ran suite(s), failed: ${failed[*]}"
  exit 1
fi
echo "script tests: $ran suite(s) passed"
