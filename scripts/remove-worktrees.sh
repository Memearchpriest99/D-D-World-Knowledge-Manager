#!/usr/bin/env bash
# Removes worktrees under .claude/worktrees whose folder name starts with <prefix>, then prunes.
# Usage: scripts/remove-worktrees.sh <prefix>
#   Branches are kept. WORKTREES_DIR overrides the folder (default: <repo>/.claude/worktrees).
set -euo pipefail

# Windows-style path (C:/...) when cygpath exists, so paths from git and from pwd compare equal.
mixed() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}

if [ $# -ne 1 ] || [ -z "$1" ]; then
  echo "usage: scripts/remove-worktrees.sh <prefix>" >&2
  exit 2
fi
prefix=$1

common=$(git rev-parse --git-common-dir)
repo=$(mixed "$(cd "$common/.." && pwd)")
dir=${WORKTREES_DIR:-$repo/.claude/worktrees}
if [ ! -d "$dir" ]; then
  echo "nothing to remove: $dir does not exist"
  git worktree prune
  exit 0
fi
dir=$(mixed "$(cd "$dir" && pwd)")

list=$(git worktree list --porcelain)
removed=0
while IFS= read -r line; do
  case "$line" in
    "worktree "*) ;;
    *) continue ;;
  esac
  wt=${line#worktree }
  case "$wt" in
    "$dir"/*) ;;
    *) continue ;;
  esac
  folder=${wt##*/}
  case "$folder" in
    "$prefix"*) ;;
    *) continue ;;
  esac
  echo "removing: $wt"
  git worktree remove -f -f "$wt"
  removed=$((removed + 1))
done <<< "$list"

git worktree prune
echo "removed $removed worktree(s) matching \"$prefix\""
