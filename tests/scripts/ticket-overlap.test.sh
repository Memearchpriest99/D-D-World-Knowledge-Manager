#!/usr/bin/env bash
# Tests for scripts/ticket-overlap.sh. Every case builds temporary .scratch folders
# and points the script at them with SCRATCH_DIR, so no real ticket is read or changed.
# Usage: bash tests/scripts/ticket-overlap.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT="$HERE/../../scripts/ticket-overlap.sh"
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

# run <slug> : runs the script against the temporary scratch folder.
run() {
  OUT=$(SCRATCH_DIR="$TMP" bash "$SCRIPT" "$1" 2>"$TMP/stderr")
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

# 1. Two ready tickets sharing a file are reported and the script exits 1.
ticket shared 01-first.md <<'TICKET'
# 01: First

**Touches:** src/treeModel.ts, docs/agents/issue-tracker.md

**Status:** ready-for-agent
TICKET
ticket shared 02-second.md <<'TICKET'
# 02: Second

**Blocked by:** None

**Status:** ready-for-agent

**Touches:** src/treeModel.ts
TICKET
run shared
expect_rc "shared file: exit code" 1
expect_out_has "shared file: pair reported" "01 <-> 02: src/treeModel.ts"

# 2. Disjoint paths print no pair and exit 0.
ticket disjoint 01-a.md <<'TICKET'
# 01: A
Touches: src/a.ts
Status: ready-for-agent
TICKET
ticket disjoint 02-b.md <<'TICKET'
# 02: B
Touches: src/b.ts
Status: ready-for-agent
TICKET
run disjoint
expect_rc "disjoint: exit code" 0
expect_out_lacks "disjoint: no pair" "<->"

# 3. A directory overlaps every file under it.
ticket dirs 01-dir.md <<'TICKET'
# 01: Dir
Touches: src/
Status: ready-for-agent
TICKET
ticket dirs 02-file.md <<'TICKET'
# 02: File
Touches: src/edgeFilter.ts
Status: ready-for-agent
TICKET
run dirs
expect_rc "directory overlap: exit code" 1
expect_out_has "directory overlap: pair reported" "01 <-> 02: src"

# 4. A name that is only a text prefix of another path is not an overlap.
ticket prefix 01-tree.md <<'TICKET'
# 01: Tree
Touches: src/tree
Status: ready-for-agent
TICKET
ticket prefix 02-treemodel.md <<'TICKET'
# 02: Tree model
Touches: src/treeModel.ts
Status: ready-for-agent
TICKET
run prefix
expect_rc "text prefix only: exit code" 0
expect_out_lacks "text prefix only: no pair" "<->"

# 5. Resolved tickets are ignored; a claimed ticket is compared with the ready ones (ticket 12);
#    bold and plain headers are both read.
ticket status 01-a.md <<'TICKET'
# 01: A
**Touches:** a.ts
**Status:** ready-for-agent
TICKET
ticket status 02-claimed.md <<'TICKET'
# 02: Claimed
Touches: a.ts
Status: claimed
TICKET
ticket status 03-resolved.md <<'TICKET'
# 03: Resolved
Touches: a.ts
Status: resolved
TICKET
ticket status 04-plain.md <<'TICKET'
# 04: Plain header
Touches: a.ts
Status: ready-for-agent
TICKET
run status
expect_rc "status filter: exit code" 1
expect_out_has "status filter: ready plain header paired" "01 <-> 04: a.ts"
expect_out_has "status filter: claimed ticket paired with a ready one, named" "01 <-> 02: a.ts (claimed: 02)"
expect_out_lacks "status filter: resolved ignored" "03"

# 6. Backticks and commas around paths are stripped. A ready ticket without
#    Touches is a warning on stderr, not a failure.
ticket marks 01-marks.md <<'TICKET'
# 01: Marks
Touches: `a.ts`, `b/c.rs`
Status: ready-for-agent
TICKET
ticket marks 02-rs.md <<'TICKET'
# 02: Rust
Touches: `b/c.rs`
Status: ready-for-agent
TICKET
ticket marks 03-none.md <<'TICKET'
# 03: No touches
Status: ready-for-agent
TICKET
run marks
expect_rc "backticks and missing Touches: exit code" 1
expect_out_has "backticks stripped" "01 <-> 02: b/c.rs"
expect_err_has "missing Touches warned by number" "03"
expect_err_has "missing Touches warning text" "no Touches"

# 7. Two tickets overlapping on two paths give one pair line.
ticket twice 01-a.md <<'TICKET'
# 01: A
Touches: a.ts, b.ts
Status: ready-for-agent
TICKET
ticket twice 02-b.md <<'TICKET'
# 02: B
Touches: a.ts, b.ts
Status: ready-for-agent
TICKET
run twice
expect_out_count "two shared paths: one pair line" "01 <-> 02" 1

# 9. Two claimed tickets are both in progress, not a plan: they are not compared with each other.
ticket claimed-pair 01-a.md <<'TICKET'
# 01: A
Touches: x.ts
Status: claimed
TICKET
ticket claimed-pair 02-b.md <<'TICKET'
# 02: B
Touches: x.ts
Status: claimed
TICKET
run claimed-pair
expect_rc "two claimed tickets: exit code" 0
expect_out_lacks "two claimed tickets: not compared" "<->"

# 8. No argument and unknown slugs exit 2.
OUT=$(SCRATCH_DIR="$TMP" bash "$SCRIPT" 2>"$TMP/stderr")
RC=$?
ERR=$(cat "$TMP/stderr")
expect_rc "no argument: usage exit" 2
run no-such-spec
expect_rc "unknown slug: exit" 2

echo "ticket-overlap tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
