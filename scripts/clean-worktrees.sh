#!/usr/bin/env bash
# Removes worktrees under .claude/worktrees that are safe to remove, and prints what it kept and why.
# A worktree is removed only when its branch is merged into the integration branch and is strictly
# behind its tip (so it has commits of its own, not a fresh worktree at the tip), its tree is clean,
# it is not locked, and no running process has its path in the command line.
# Usage: scripts/clean-worktrees.sh [--dry-run] [integration-branch]
#   The integration branch defaults to $INTEGRATION. Branches are always kept.
#   Output: "would remove: <path>" or "removed: <path>", "kept: <path> (branch <b>): <reason>",
#   then a summary line. Exit 0 when it ran, 1 when a removal failed, 2 on usage error.
#   WORKTREES_DIR overrides the folder (default: <repo>/.claude/worktrees).
#   CLEAN_WORKTREES_CMDLINES names a file of command lines used instead of the live process list
#   (the tests use this).
#   A folder Windows cannot delete with its normal path ("Filename too long") is removed through
#   the extended-path form (\\?\C:\...) with PowerShell, then pruned.
set -euo pipefail

usage() {
  echo "usage: scripts/clean-worktrees.sh [--dry-run] [integration-branch]" >&2
  exit 2
}

# Windows-style path (C:/...) when cygpath exists, so paths from git and from pwd compare equal.
mixed() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -l -m "$1"; else printf '%s\n' "$1"; fi
}

dry_run=0
positional=()
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry_run=1 ;;
    -*) usage ;;
    *) positional+=("$arg") ;;
  esac
done
if [ "${#positional[@]}" -gt 1 ]; then
  usage
fi
integration=${positional[0]:-${INTEGRATION:-}}
if [ -z "$integration" ]; then
  echo "error: name the integration branch, or set INTEGRATION" >&2
  usage
fi
if ! git rev-parse --verify --quiet "$integration^{commit}" >/dev/null; then
  echo "error: integration branch $integration not found" >&2
  exit 2
fi

common=$(git rev-parse --git-common-dir)
repo=$(mixed "$(cd "$common/.." && pwd)")
dir=${WORKTREES_DIR:-$repo/.claude/worktrees}
if [ ! -d "$dir" ]; then
  echo "nothing to clean: $dir does not exist"
  exit 0
fi
dir=$(mixed "$(cd "$dir" && pwd)")

# Command lines of running processes, one per line. procs_ok is 1 only when the list was read and is not empty;
# otherwise no worktree can be shown to be free, so every one is kept (ticket 12).
procs=""
procs_loaded=0
procs_ok=0
load_procs() {
  local rc=0 out=""
  procs_loaded=1
  if [ -n "${CLEAN_WORKTREES_CMDLINES:-}" ]; then
    out=$(cat "$CLEAN_WORKTREES_CMDLINES" 2>/dev/null) || rc=$?
  elif command -v powershell.exe >/dev/null 2>&1; then
    out=$(powershell.exe -NoProfile -Command 'Get-CimInstance Win32_Process | ForEach-Object { $_.CommandLine }' 2>/dev/null | tr -d '\r') || rc=$?
  else
    out=$(ps -eo args 2>/dev/null) || rc=$?
  fi
  procs=$out
  if [ "$rc" -eq 0 ] && [ -n "$out" ]; then
    procs_ok=1
  fi
}

# process_list_ok: true when the process list could be read (loaded once, on first use).
process_list_ok() {
  if [ "$procs_loaded" -eq 0 ]; then
    load_procs
  fi
  [ "$procs_ok" -eq 1 ]
}

# in_use <path>: true when a process command line names the path, with / or \ separators.
# A here-string, not a pipe: grep -q exiting early must not SIGPIPE a writer under pipefail.
in_use() {
  local fwd=$1 back=${1//\//\\}
  grep -qiF -e "$fwd" -e "$back" <<< "$procs"
}

# Reads "git worktree list --porcelain" into parallel arrays.
wt_paths=()
wt_branches=()
wt_locked=()
cur=""
br=""
locked=0
flush() {
  if [ -n "$cur" ]; then
    wt_paths+=("$cur")
    wt_branches+=("$br")
    wt_locked+=("$locked")
  fi
  cur=""
  br=""
  locked=0
}
while IFS= read -r line || [ -n "$line" ]; do
  line=${line%$'\r'}
  case "$line" in
    "worktree "*) flush; cur=${line#worktree } ;;
    "branch refs/heads/"*) br=${line#branch refs/heads/} ;;
    "locked"*) locked=1 ;;
    "") flush ;;
  esac
done <<< "$(git worktree list --porcelain)"
flush

# remove_worktree <path>: git's own removal first; then, if the folder is still there (long
# paths), delete it through the extended-path form and prune the worktree record.
remove_worktree() {
  local wt=$1
  if git worktree remove "$wt" >/dev/null 2>&1; then
    return 0
  fi
  if [ -e "$wt" ] && command -v cygpath >/dev/null 2>&1; then
    # The extended-path form is passed through an environment variable: cmd's rd rejects it.
    CLEAN_WORKTREES_EXT_PATH='\\?\'"$(cygpath -w "$wt")" \
      powershell.exe -NoProfile -Command 'Remove-Item -LiteralPath $env:CLEAN_WORKTREES_EXT_PATH -Recurse -Force -ErrorAction SilentlyContinue' \
      >/dev/null 2>&1 || true
  fi
  git worktree prune
  [ ! -e "$wt" ]
}

removed=0
kept=0
failed=0
integ_tip=$(git rev-parse "$integration^{commit}")
for i in "${!wt_paths[@]}"; do
  wt=${wt_paths[i]}
  br=${wt_branches[i]}
  case "$wt" in
    "$dir"/*) ;;
    *) continue ;;
  esac

  reason=""
  if [ "${wt_locked[i]}" -eq 1 ]; then
    reason="locked worktree"
  elif [ "$br" = "$integration" ]; then
    reason="it is the integration branch's own worktree"
  elif [ -z "$br" ]; then
    reason="detached HEAD, no branch to check"
  elif [ ! -d "$wt" ]; then
    reason="folder missing (pruned below)"
  elif ! git merge-base --is-ancestor "$br" "$integration" 2>/dev/null; then
    reason="not merged into $integration"
  elif [ "$(git rev-parse "refs/heads/$br")" = "$integ_tip" ]; then
    reason="no commits of its own yet; may be in use; remove by hand"
  elif ! status=$(git -C "$wt" status --porcelain 2>/dev/null); then
    reason="cannot read its status"
  elif [ -n "$status" ]; then
    reason="uncommitted changes"
  elif ! process_list_ok; then
    reason="cannot read the process list"
  elif in_use "$wt"; then
    reason="running process"
  fi

  if [ -n "$reason" ]; then
    echo "kept: $wt (branch $br): $reason"
    kept=$((kept + 1))
    continue
  fi

  if [ "$dry_run" -eq 1 ]; then
    echo "would remove: $wt (branch $br)"
    removed=$((removed + 1))
  elif remove_worktree "$wt"; then
    echo "removed: $wt (branch $br)"
    removed=$((removed + 1))
  else
    echo "failed: $wt (branch $br): could not delete the folder"
    failed=$((failed + 1))
  fi
done

if [ "$dry_run" -eq 0 ]; then
  git worktree prune
  echo "removed $removed worktree(s); kept $kept"
else
  echo "dry run: would remove $removed worktree(s); kept $kept"
fi
[ "$failed" -eq 0 ]
