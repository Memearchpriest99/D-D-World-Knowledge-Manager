#!/usr/bin/env bash
# Tests for scripts/ticket-review-gate.sh. Every case writes temporary ticket files and
# passes them to the script, so no real ticket is read or changed.
# Usage: bash tests/scripts/ticket-review-gate.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT="$HERE/../../scripts/ticket-review-gate.sh"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

PASS=0
FAILS=0
OUT=""
ERR=""
RC=0

# ticket <name> : writes stdin to $TMP/<name> and prints its path.
ticket() {
  cat > "$TMP/$1"
  printf '%s' "$TMP/$1"
}

# run <file> : runs the gate on one ticket file.
run() {
  OUT=$(bash "$SCRIPT" "$1" 2>"$TMP/stderr")
  RC=$?
  ERR=$(cat "$TMP/stderr")
}

pass() { PASS=$((PASS + 1)); }
fail() {
  FAILS=$((FAILS + 1))
  echo "FAIL: $1"
  echo "      rc=$RC"
  echo "      stdout: $OUT"
  echo "      stderr: $ERR"
}

expect_rc() {
  if [ "$RC" -eq "$2" ]; then pass; else fail "$1 (expected exit $2)"; fi
}
expect_err_has() {
  if printf '%s\n' "$ERR" | grep -qF -- "$2"; then pass; else fail "$1 (stderr should contain: $2)"; fi
}

# 1. Review: required with no Answer section: the gate refuses.
f=$(ticket required-no-answer.md <<'TICKET'
# 01: Risky
**Blocked by:** None
**Review:** required
**Status:** ready-for-agent
TICKET
)
run "$f"
expect_rc "required, no answer: exit 1" 1
expect_err_has "required, no answer: names the ticket" "required-no-answer.md"

# 2. Review: required, an Answer section without a Review result line: refuses.
f=$(ticket required-no-result.md <<'TICKET'
# 02: Risky, answered but not reviewed
**Review:** required
**Status:** resolved

## Answer

Built the scheduler. Tests pass.
TICKET
)
run "$f"
expect_rc "required, answer without review result: exit 1" 1

# 3. Review: required, a Review result line in the Answer section: passes.
f=$(ticket required-with-result.md <<'TICKET'
# 03: Risky, reviewed
**Review:** required
**Status:** resolved

## Answer

Built the scheduler.

Review result: PASS, two findings fixed (commit abc1234).
TICKET
)
run "$f"
expect_rc "required, review result present: exit 0" 0

# 4. The plain (non-bold) header form is read the same way.
f=$(ticket plain-header.md <<'TICKET'
# 04: Plain header
Review: required
Status: resolved

## Answer
TICKET
)
run "$f"
expect_rc "plain header, no result: exit 1" 1

# 5. A Review result line outside the Answer section (in Comments) does not count.
f=$(ticket result-in-comments.md <<'TICKET'
# 05: Result only in comments
**Review:** required
**Status:** resolved

## Answer

Built it.

## Comments

Review result: PASS
TICKET
)
run "$f"
expect_rc "result outside Answer: exit 1" 1

# 6. A Review result line must start the line: prose mentioning it does not count.
f=$(ticket result-mid-line.md <<'TICKET'
# 06: Mid-line mention
**Review:** required
**Status:** resolved

## Answer

Sent to the reviewer; the Review result: is pending.
TICKET
)
run "$f"
expect_rc "mid-line result: exit 1" 1

# 7. Low-risk tickets (no Review line, or another value) never need a result.
f=$(ticket no-review-line.md <<'TICKET'
# 07: Low risk
**Status:** resolved

## Answer

Renamed a label.
TICKET
)
run "$f"
expect_rc "no review line: exit 0" 0

f=$(ticket review-optional.md <<'TICKET'
# 08: Optional
**Review:** optional
**Status:** resolved

## Answer
TICKET
)
run "$f"
expect_rc "review optional: exit 0" 0

# 9. A Review: required line in the body, after the first section heading, is not the header.
f=$(ticket required-in-body.md <<'TICKET'
# 09: Body mention
**Status:** resolved

## Notes

**Review:** required
TICKET
)
run "$f"
expect_rc "required only in body: exit 0" 0

# 10. A CRLF ticket is read the same way as an LF one.
printf '# 10: CRLF\r\n**Review:** required\r\n**Status:** resolved\r\n\r\n## Answer\r\n\r\nReview result: PASS\r\n' > "$TMP/crlf.md"
run "$TMP/crlf.md"
expect_rc "CRLF with result: exit 0" 0

# 11. Usage and missing file exit 2.
OUT=$(bash "$SCRIPT" 2>"$TMP/stderr")
RC=$?
expect_rc "no argument: usage exit" 2
run "$TMP/does-not-exist.md"
expect_rc "missing file: exit" 2

echo "ticket-review-gate tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
