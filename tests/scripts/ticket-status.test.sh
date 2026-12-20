#!/usr/bin/env bash
# Tests for scripts/ticket-status.sh. Every case builds temporary .scratch folders
# and points the script at them with SCRATCH_DIR, so no real ticket is read or changed.
# Usage: bash tests/scripts/ticket-status.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT="$HERE/../../scripts/ticket-status.sh"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

PASS=0
FAILS=0
OUT=""
ERR=""
RC=0

# ticket <slug> <file> : writes stdin as the ticket file.
ticket() {
  mkdir -p "$TMP/$1/issues"
  cat > "$TMP/$1/issues/$2"
}

# run <args...> : runs the script against the temporary scratch folder.
run() {
  OUT=$(SCRATCH_DIR="$TMP" bash "$SCRIPT" "$@" 2>"$TMP/stderr")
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
expect_out_has() {
  if printf '%s\n' "$OUT" | grep -qF -- "$2"; then pass; else fail "$1 (stdout should contain: $2)"; fi
}
expect_out_lacks() {
  if printf '%s\n' "$OUT" | grep -qF -- "$2"; then fail "$1 (stdout should not contain: $2)"; else pass; fi
}
expect_err_has() {
  if printf '%s\n' "$ERR" | grep -qF -- "$2"; then pass; else fail "$1 (stderr should contain: $2)"; fi
}
expect_out_count() {
  local n
  n=$(printf '%s\n' "$OUT" | grep -cF -- "$2")
  if [ "$n" -eq "$3" ]; then pass; else fail "$1 (expected $3 lines with: $2, got $n)"; fi
}

# 1. Both header formats are read: bold keys with Blocked by and Touches, and the
#    older plain Status line on the first line with no Blocked by line at all.
ticket both 01-bold.md <<'TICKET'
# 01: Bold header
**Blocked by:** None (can start immediately)
**Touches:** `src/a.ts`, `src/b/`
**Status:** ready-for-agent
TICKET
ticket both 02-plain.md <<'TICKET'
Status: resolved
Type: task

# 02: Plain header
TICKET
run both
expect_rc "both formats: exit code" 0
expect_out_has "bold status read" "01"
expect_out_has "bold status value" "ready-for-agent"
expect_out_has "bold touches read" "src/a.ts"
expect_out_has "plain status read" "resolved"
expect_out_has "plain ticket title read" "Plain header"

# 2. A ticket with no Status line prints unknown and is counted, not skipped.
ticket nostatus 01-none.md <<'TICKET'
# 01: No status line at all
**Blocked by:** None
TICKET
run nostatus
expect_rc "missing status: exit code" 0
expect_out_has "missing status printed" "unknown"
expect_out_has "missing status title printed" "No status line at all"
expect_out_has "missing status counted in summary" "1 unknown"

# 3. Blocked by lists only ticket numbers; title words with digits are not blockers.
ticket blockers 01-a.md <<'TICKET'
# 01: A
**Blocked by:** None (can start immediately)
**Status:** resolved
TICKET
ticket blockers 02-b.md <<'TICKET'
# 02: B
**Blocked by:** 01 (both move code out), 13 Schema v7, 16 N hops and All hops with a 500-Node cap
**Status:** ready-for-agent
TICKET
ticket blockers 03-c.md <<'TICKET'
# 03: C
**Blocked by:** 01, and the open question on the Session Log flag
**Status:** ready-for-agent
TICKET
run blockers
expect_rc "blockers: exit code" 0
expect_out_has "numbers parsed from prose and titles" "blocked by: 01, 13, 16"
expect_out_has "prose-only tail adds nothing" "03  ready-for-agent"
expect_out_has "no blockers printed as none" "blocked by: none"

# 4. --frontier lists only startable tickets: ready, every blocker resolved.
ticket frontier 01-done.md <<'TICKET'
# 01: Done
**Blocked by:** None
**Status:** resolved (merged on integration/x)
TICKET
ticket frontier 02-open.md <<'TICKET'
# 02: Open, blocked by a ready ticket
**Blocked by:** 03
**Status:** ready-for-agent
TICKET
ticket frontier 03-ready.md <<'TICKET'
# 03: Ready
**Blocked by:** 01
**Status:** ready-for-agent
TICKET
ticket frontier 04-claimed.md <<'TICKET'
# 04: Claimed and unblocked
**Blocked by:** None
**Status:** claimed
TICKET
ticket frontier 05-after-claimed.md <<'TICKET'
# 05: Ready, blocked by a claimed ticket
**Blocked by:** 04
**Status:** ready-for-agent
TICKET
ticket frontier 06-unknown.md <<'TICKET'
# 06: No status
**Blocked by:** None
TICKET
run frontier --frontier
expect_rc "frontier: exit code" 0
expect_out_has "frontier: ready and unblocked listed" "03  ready-for-agent"
expect_out_lacks "frontier: blocked ready ticket hidden" "02  ready-for-agent"
expect_out_lacks "frontier: claimed ticket hidden" "04  claimed"
expect_out_lacks "frontier: ticket behind claimed hidden" "05  ready-for-agent"
expect_out_lacks "frontier: unknown status hidden" "06  unknown"
expect_out_lacks "frontier: resolved ticket hidden" "01  resolved"

# 5. The full listing shows every ticket, including ones the frontier hides.
run frontier
expect_out_has "listing: claimed shown" "04  claimed"
expect_out_has "listing: blocked ticket shown" "02  ready-for-agent"

# 6. A cycle in Blocked by is reported and the script still finishes.
ticket cycle 01-x.md <<'TICKET'
# 01: X
**Blocked by:** 02
**Status:** ready-for-agent
TICKET
ticket cycle 02-y.md <<'TICKET'
# 02: Y
**Blocked by:** 01
**Status:** ready-for-agent
TICKET
run cycle
expect_rc "cycle: script finishes with exit 0" 0
expect_err_has "cycle: reported on stderr" "cycle"
expect_err_has "cycle: names the tickets" "01"
expect_out_has "cycle: both tickets still listed" "02  ready-for-agent"
run cycle --frontier
expect_out_lacks "cycle: members are not startable" "01  ready-for-agent"

# 7. --json prints the same data as a JSON array.
run both --json
expect_rc "json: exit code" 0
expect_out_has "json: array opens" "["
expect_out_has "json: number field" "\"number\":\"01\""
expect_out_has "json: status field" "\"status\":\"ready-for-agent\""
expect_out_has "json: touches array" "\"touches\":[\"src/a.ts\",\"src/b/\"]"
expect_out_has "json: format field kept per ticket" "\"spec\":\"both\""
run frontier --json --frontier
expect_out_has "json with frontier: only startable" "\"title\":\"Ready\""
expect_out_lacks "json with frontier: blocked hidden" "Open, blocked"

# 8. A single slug scans only that folder; no slug scans every folder, and each
#    line names its folder.
run
expect_rc "all folders: exit code" 0
expect_out_has "all folders: blockers listed" "blockers/02"
expect_out_has "all folders: nostatus listed" "nostatus/01"
run nostatus
expect_out_lacks "one folder: other folders hidden" "blockers/"

# 9. Usage errors exit 2: a slug with a bad character, and an unknown slug.
OUT=$(SCRATCH_DIR="$TMP" bash "$SCRIPT" "bad/slug" 2>"$TMP/stderr")
RC=$?
ERR=$(cat "$TMP/stderr")
expect_rc "bad slug: usage exit" 2
run no-such-spec
expect_rc "unknown slug: exit" 2
run --bogus-flag
expect_rc "unknown flag: exit" 2

# 10. A "Review: required" header line is shown for that ticket only; a ticket without
#     it, or with it only in the body, shows no review line.
ticket review 01-risky.md <<'TICKET'
# 01: Risky ticket
**Blocked by:** None
**Review:** required
**Status:** ready-for-agent
TICKET
ticket review 02-plain.md <<'TICKET'
# 02: Plain risky ticket
Review: required
Status: ready-for-agent
TICKET
ticket review 03-low.md <<'TICKET'
# 03: Low risk ticket
**Status:** ready-for-agent
## Notes

**Review:** required
TICKET
run review
expect_rc "review: exit code" 0
expect_out_has "review: bold header shown" "Review: required"
expect_out_count "review: shown for the two header tickets only" "Review: required" 2
run review --json
expect_out_has "json: review flag true" "\"review_required\":true"
expect_out_has "json: review flag false" "\"review_required\":false"

echo "ticket-status tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
