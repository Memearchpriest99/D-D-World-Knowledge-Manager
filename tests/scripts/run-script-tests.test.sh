#!/usr/bin/env bash
# Tests for scripts/run-script-tests.sh, the gate step that runs every tests/scripts/*.test.sh.
# The cases use temporary folders through SCRIPT_TESTS_DIR, so the real suites are not run from here.
# Usage: bash tests/scripts/run-script-tests.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT="$HERE/../.."
SCRIPT="$ROOT/scripts/run-script-tests.sh"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

PASS=0
FAILS=0
OUT=""
RC=0

pass() { PASS=$((PASS + 1)); }
fail() {
  FAILS=$((FAILS + 1))
  echo "FAIL: $1"
  echo "      rc=$RC"
  echo "      stdout: $OUT"
}
expect_rc() {
  if [ "$RC" -eq "$2" ]; then pass; else fail "$1 (expected exit $2)"; fi
}
expect_out_has() {
  if printf '%s\n' "$OUT" | grep -qF -- "$2"; then pass; else fail "$1 (stdout should contain: $2)"; fi
}

# run <folder> : runs the gate step over one folder of suites.
run() {
  OUT=$(SCRIPT_TESTS_DIR="$1" bash "$SCRIPT" 2>&1)
  RC=$?
}

# 1. Every suite passes: exit 0.
mkdir -p "$TMP/all-pass"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TMP/all-pass/a.test.sh"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TMP/all-pass/b.test.sh"
run "$TMP/all-pass"
expect_rc "all suites pass: exit" 0
expect_out_has "all suites pass: both named" "PASS b.test.sh"

# 2. One suite fails: exit 1, and that suite is named. The others still run.
mkdir -p "$TMP/one-fails"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TMP/one-fails/a.test.sh"
printf '#!/usr/bin/env bash\necho "assertion: x"\nexit 1\n' > "$TMP/one-fails/b.test.sh"
printf '#!/usr/bin/env bash\necho "ran after the failure"\nexit 0\n' > "$TMP/one-fails/c.test.sh"
run "$TMP/one-fails"
expect_rc "one suite fails: exit" 1
expect_out_has "one suite fails: failing suite named" "FAIL b.test.sh"
expect_out_has "one suite fails: later suite still ran" "ran after the failure"

# 3. No suites at all is a failure, not a silent pass.
mkdir -p "$TMP/none"
run "$TMP/none"
expect_rc "no suites: exit" 1

# 4. The gate calls this runner, so the suites run in check.sh.
if grep -qF 'run-script-tests.sh' "$ROOT/scripts/check.sh"; then pass; else fail "check.sh runs the script tests"; fi

echo "run-script-tests tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
