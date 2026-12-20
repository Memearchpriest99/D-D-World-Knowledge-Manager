#!/usr/bin/env bash
# Tests for scripts/clean-worktrees.sh. Every case builds a temporary repo with worktrees under
# it and points the script at them with WORKTREES_DIR, so no real worktree is read or removed.
# CLEAN_WORKTREES_CMDLINES replaces the process list with a file of command lines.
# Usage: bash tests/scripts/clean-worktrees.test.sh
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT="$HERE/../../scripts/clean-worktrees.sh"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

PASS=0
FAILS=0
OUT=""
ERR=""
RC=0

# mixed_path <path> : the C:/ form git and the script print for a path.
mixed_path() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf "%s" "$1"; fi
}

# to_win <path> : the Windows form of a path, as a process command line would show it.
to_win() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi
}

REPO="$TMP/repo"
WT="$TMP/wt"
WTM=$(mixed_path "$WT")
PROCS="$TMP/procs.txt"

mkdir -p "$REPO" "$WT"
cd "$REPO" || exit 1
git init -q -b main .
git config user.email test@example.com
git config user.name test
echo base > base.txt
echo "build/" > .gitignore
git add base.txt .gitignore
git commit -qm base
git branch integration

# merged-clean: at the integration tip, nothing uncommitted, but an ignored build folder
# (as node_modules or target would be). Should be removed, ignored folder included.
git worktree add -q -b merged-clean "$WT/merged-clean" integration
mkdir -p "$WT/merged-clean/build" && echo out > "$WT/merged-clean/build/out.txt"

# unmerged: has a commit the integration branch does not have. Kept.
git worktree add -q -b unmerged "$WT/unmerged" integration
(cd "$WT/unmerged" && echo work > work.txt && git add work.txt && git commit -qm work)

# dirty: merged, but has an untracked file. Kept.
git worktree add -q -b dirty "$WT/dirty" integration
echo scratch > "$WT/dirty/untracked.txt"

# in-use: merged and clean, but a running process runs from it. Kept.
git worktree add -q -b in-use "$WT/in-use" integration
{
  echo "node $(to_win "$WT/in-use")\\server.js"
} > "$PROCS"

# locked: merged and clean, but locked with git worktree lock. Kept.
git worktree add -q -b locked "$WT/locked" integration
git worktree lock "$WT/locked"

# run [args] : runs the script from the temporary repo with the temporary worktrees folder.
run() {
  OUT=$(cd "$REPO" && WORKTREES_DIR="$WT" INTEGRATION=integration CLEAN_WORKTREES_CMDLINES="$PROCS" \
    bash "$SCRIPT" "$@" 2>"$TMP/stderr")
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
expect_dir() {
  if [ -d "$2" ]; then pass; else fail "$1 (folder should exist: $2)"; fi
}
expect_no_dir() {
  if [ -e "$2" ]; then fail "$1 (folder should be gone: $2)"; else pass; fi
}
expect_branch() {
  if git show-ref --verify --quiet "refs/heads/$2"; then pass; else fail "$1 (branch should exist: $2)"; fi
}

# 1. Dry run: prints what it would remove and why it keeps the rest; removes nothing.
run --dry-run
expect_rc "dry run: exit code" 0
expect_out_has "dry run: merged clean worktree listed as removable" "would remove: $WTM/merged-clean"
expect_out_has "dry run: unmerged kept with reason" "kept: $WTM/unmerged (branch unmerged): not merged into integration"
expect_out_has "dry run: dirty kept with reason" "kept: $WTM/dirty (branch dirty): uncommitted changes"
expect_out_has "dry run: in-use kept with reason" "kept: $WTM/in-use (branch in-use): running process"
expect_out_has "dry run: locked kept with reason" "kept: $WTM/locked (branch locked): locked worktree"
expect_dir "dry run: merged clean folder untouched" "$WT/merged-clean"
expect_dir "dry run: unmerged folder untouched" "$WT/unmerged"
expect_dir "dry run: dirty folder untouched" "$WT/dirty"
expect_dir "dry run: in-use folder untouched" "$WT/in-use"

# 2. Real run: removes only the merged clean worktree, keeps its branch, and keeps the others.
run
expect_rc "real run: exit code" 0
expect_out_has "real run: removal reported" "removed: $WTM/merged-clean (branch merged-clean)"
expect_out_has "real run: unmerged kept" "kept: $WTM/unmerged (branch unmerged): not merged into integration"
expect_no_dir "real run: merged clean folder removed" "$WT/merged-clean"
expect_dir "real run: unmerged folder kept" "$WT/unmerged"
expect_dir "real run: dirty folder kept" "$WT/dirty"
expect_dir "real run: in-use folder kept" "$WT/in-use"
expect_dir "real run: locked folder kept" "$WT/locked"
expect_branch "real run: branch of removed worktree kept" merged-clean
if git worktree list --porcelain | grep -q "merged-clean"; then
  fail "real run: git no longer lists the removed worktree"
else
  pass
fi

# 3. A second run has nothing left to remove and still keeps the others.
run
expect_rc "second run: exit code" 0
expect_out_has "second run: nothing to remove" "removed 0 worktree(s)"
expect_dir "second run: unmerged still there" "$WT/unmerged"

# 4. No integration branch named (neither argument nor INTEGRATION) is a usage error.
OUT=$(cd "$REPO" && env -u INTEGRATION WORKTREES_DIR="$WT" bash "$SCRIPT" --dry-run 2>"$TMP/stderr")
RC=$?
ERR=$(cat "$TMP/stderr")
expect_rc "no integration branch: usage exit" 2
expect_out_lacks "no integration branch: nothing printed to stdout" "would remove"

echo "clean-worktrees tests: $PASS passed, $FAILS failed"
[ "$FAILS" -eq 0 ]
