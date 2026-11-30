#!/usr/bin/env bash
# Creates a worktree at .claude/worktrees/<name> on a new branch <name>.
# Usage: scripts/new-worktree.sh [--install] <name> [base-ref]
#   base-ref defaults to $INTEGRATION, else HEAD.
#   --install runs npm ci in the new worktree.
#   WORKTREES_DIR overrides the folder (default: <repo>/.claude/worktrees).
set -euo pipefail

# Windows-style path (C:/...) when cygpath exists, so paths from git and from pwd compare equal.
mixed() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}

install=0
if [ "${1:-}" = "--install" ]; then
  install=1
  shift
fi
if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "usage: scripts/new-worktree.sh [--install] <name> [base-ref]" >&2
  exit 2
fi

name=$1
base=${2:-${INTEGRATION:-HEAD}}
case "$name" in
  ""|-*|*[!A-Za-z0-9._-]*)
    echo "error: name may use only letters, digits, dot, dash and underscore" >&2
    exit 2
    ;;
esac

common=$(git rev-parse --git-common-dir)
repo=$(mixed "$(cd "$common/.." && pwd)")
dir=${WORKTREES_DIR:-$repo/.claude/worktrees}
mkdir -p "$dir"
dir=$(mixed "$(cd "$dir" && pwd)")
path=$dir/$name

if [ -e "$path" ]; then
  echo "error: $path already exists" >&2
  exit 1
fi
if git show-ref --verify --quiet "refs/heads/$name"; then
  echo "error: branch $name already exists" >&2
  exit 1
fi
if ! git rev-parse --verify --quiet "$base^{commit}" >/dev/null; then
  echo "error: base ref $base not found" >&2
  exit 1
fi

git worktree add -b "$name" "$path" "$base"

echo "worktree: $path"
echo "based on: $(git rev-parse --short "$base")"
echo "export CARGO_TARGET_DIR=\"$repo/.claude/target-shared\""
if [ "$install" -eq 1 ]; then
  (cd "$path" && npm ci)
else
  echo "note: run npm ci in the worktree before building (or re-run with --install)"
fi
