#!/usr/bin/env bash
# Tests for scripts/check-trailers.sh. Every case builds a temporary git repo and runs the
# script inside it, so no real commit is read or changed.
# Usage: bash tests/scripts/check-trailers.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT="$HERE/../../scripts/check-trailers.sh"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

GOOD='Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>'
WRONG='Co-Authored-By: Claude Haiku 5.5 <noreply@anthropic.com>'
HUMAN='Authored-By: human'

PASS=0
FAILS=0
OUT=""
ERR=""
RC=0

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

# new_repo <name> : a fresh repo whose only branch is main, with one trailer-free root commit.
new_repo() {
  local dir="$TMP/$1"
  mkdir -p "$dir"
  git -C "$dir" init -q
  git -C "$dir" symbolic-ref HEAD refs/heads/main
  git -C "$dir" config user.name tester
  git -C "$dir" config user.email tester@example.invalid
  git -C "$dir" commit -q --allow-empty -m "root without trailer"
}

# commit <repo> <subject> [trailer] : an empty commit, with the trailer as its own paragraph when given.
commit() {
  local dir=$1 subject=$2 trailer=${3:-}
  if [ -n "$trailer" ]; then
    git -C "$dir" commit -q --allow-empty -m "$subject" -m "$trailer"
  else
    git -C "$dir" commit -q --allow-empty -m "$subject"
  fi
}

# run <repo> [INTEGRATION value or "unset"] : runs the script inside the repo. CHECK_TRAILER is unset
# unless a test sets it through the environment of its own call (see below).
run() {
  local dir=$1 base=${2:-unset}
  if [ "$base" = unset ]; then
    OUT=$(cd "$dir" && env -u INTEGRATION -u CHECK_TRAILER bash "$SCRIPT" 2>"$TMP/stderr")
  else
    OUT=$(cd "$dir" && env -u CHECK_TRAILER INTEGRATION=$base bash "$SCRIPT" 2>"$TMP/stderr")
  fi
  RC=$?
  ERR=$(cat "$TMP/stderr")
}

# 1. Every commit on the feature branch carries the exact trailer: pass.
new_repo good
git -C "$TMP/good" checkout -q -b feature
commit "$TMP/good" "first" "$GOOD"
commit "$TMP/good" "second" "$GOOD"
run "$TMP/good"
expect_rc "all commits carry the trailer: exit" 0
expect_out_lacks "all commits carry the trailer: no offender listed" "missing"

# 2. One commit without the trailer: fail, and the commit is named by hash and subject.
new_repo missing
git -C "$TMP/missing" checkout -q -b feature
commit "$TMP/missing" "has it" "$GOOD"
commit "$TMP/missing" "forgot the trailer"
BAD=$(git -C "$TMP/missing" rev-parse --short HEAD)
run "$TMP/missing"
expect_rc "one commit missing: exit" 1
expect_out_has "one commit missing: named by hash" "$BAD"
expect_out_has "one commit missing: named by subject" "forgot the trailer"
expect_out_lacks "one commit missing: good commit not named" "has it"

# 3. The wrong model name is not the exact trailer: fail.
new_repo wrong
git -C "$TMP/wrong" checkout -q -b feature
commit "$TMP/wrong" "haiku trailer" "$WRONG"
run "$TMP/wrong"
expect_rc "wrong model name: exit" 1
expect_out_has "wrong model name: named" "haiku trailer"

# 4. A merge commit without the trailer is an offender too.
new_repo merge
git -C "$TMP/merge" checkout -q -b side
commit "$TMP/merge" "side work" "$GOOD"
git -C "$TMP/merge" checkout -q main
git -C "$TMP/merge" checkout -q -b feature
commit "$TMP/merge" "feature work" "$GOOD"
git -C "$TMP/merge" merge -q --no-ff side -m "Merge side into feature"
MERGE=$(git -C "$TMP/merge" rev-parse --short HEAD)
run "$TMP/merge"
expect_rc "merge commit without trailer: exit" 1
expect_out_has "merge commit without trailer: named by hash" "$MERGE"
expect_out_has "merge commit without trailer: named by subject" "Merge side into feature"

# 5. Commits that are not in the base are not checked: with INTEGRATION set to the
#    branch the feature is based on, a trailer-less commit below that base passes.
new_repo base
git -C "$TMP/base" checkout -q -b integration
commit "$TMP/base" "old work without trailer"
git -C "$TMP/base" checkout -q -b feature
commit "$TMP/base" "new work" "$GOOD"
run "$TMP/base" integration
expect_rc "INTEGRATION base ignores older commits: exit" 0
expect_out_lacks "INTEGRATION base ignores older commits: old commit not named" "old work"

# 6. Without INTEGRATION the base is main, so the same older commit is checked and fails.
run "$TMP/base"
expect_rc "default base main checks older commits: exit" 1
expect_out_has "default base main checks older commits: named" "old work without trailer"

# 7. On main itself the check is skipped, even with trailer-less commits.
new_repo onmain
commit "$TMP/onmain" "no trailer on main"
run "$TMP/onmain"
expect_rc "on main: skipped with exit 0" 0
expect_out_has "on main: says skipped" "skipped"

# 8. The output gives the fix command, with the exact trailer line, and the human escape (ticket 12).
run "$TMP/missing"
expect_out_has "fix command printed" "git rebase --rebase-merges --exec"
expect_out_has "fix command carries the exact trailer" "$GOOD"
expect_out_has "fix text names the human escape" "$HUMAN"

# 9. A commit the DM wrote by hand, with the line "Authored-By: human" and no Claude trailer, is exempt.
new_repo human
git -C "$TMP/human" checkout -q -b feature
commit "$TMP/human" "handwritten fix" "$HUMAN"
run "$TMP/human"
expect_rc "human marker exempts the commit: exit" 0
expect_out_lacks "human marker exempts the commit: not named" "handwritten fix"

# 10. The human marker does not excuse a Claude trailer: a wrong model still fails.
new_repo human-wrong
git -C "$TMP/human-wrong" checkout -q -b feature
commit "$TMP/human-wrong" "marked but haiku" "$HUMAN
$WRONG"
run "$TMP/human-wrong"
expect_rc "human marker with a wrong model trailer: exit" 1
expect_out_has "human marker with a wrong model trailer: named" "marked but haiku"

# 11. CHECK_TRAILER replaces the expected trailer: the override passes, the default then fails.
new_repo override
git -C "$TMP/override" checkout -q -b feature
CUSTOM='Co-Authored-By: Test Model <test@example.invalid>'
commit "$TMP/override" "custom trailer" "$CUSTOM"
OUT=$(cd "$TMP/override" && CHECK_TRAILER="$CUSTOM" INTEGRATION=main bash "$SCRIPT" 2>"$TMP/stderr")
RC=$?
ERR=$(cat "$TMP/stderr")
expect_rc "CHECK_TRAILER override passes its own trailer: exit" 0
commit "$TMP/override" "default trailer" "$GOOD"
OUT=$(cd "$TMP/override" && CHECK_TRAILER="$CUSTOM" INTEGRATION=main bash "$SCRIPT" 2>"$TMP/stderr")
RC=$?
ERR=$(cat "$TMP/stderr")
expect_rc "CHECK_TRAILER override rejects the default trailer: exit" 1
expect_out_has "CHECK_TRAILER override rejects the default trailer: named" "default trailer"
expect_out_has "CHECK_TRAILER override: fix text carries the override" "$CUSTOM"

echo "check-trailers tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
