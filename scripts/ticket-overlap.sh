#!/usr/bin/env bash
# Prints every pair of ready-for-agent tickets in one spec whose Touches paths overlap.
# Usage: scripts/ticket-overlap.sh <slug>
#   Reads .scratch/<slug>/issues/*.md (see docs/agents/issue-tracker.md for the template).
#   Output: one line per overlapping pair, "NN <-> MM: path[, path...]", then a summary.
#   Exit 0 when no pair overlaps, 1 when at least one does, 2 on usage or a missing spec.
#   A ready ticket with no Touches line is a warning on stderr; it is not counted as an overlap.
#   Two paths overlap when they are equal, or one is a directory (followed by "/") holding the other.
#   SCRATCH_DIR overrides the .scratch folder (the tests use this); by default it is the
#   .scratch of the main checkout, since .scratch is gitignored and absent from worktrees.
set -euo pipefail

if [ $# -ne 1 ] || [ -z "$1" ]; then
  echo "usage: scripts/ticket-overlap.sh <slug>" >&2
  exit 2
fi
slug=$1
case "$slug" in
  *[!A-Za-z0-9._-]*|-*)
    echo "error: slug may use only letters, digits, dot, dash and underscore" >&2
    exit 2
    ;;
esac

if [ -n "${SCRATCH_DIR:-}" ]; then
  scratch=$SCRATCH_DIR
else
  common=$(git rev-parse --git-common-dir)
  scratch=$(cd "$common/.." && pwd)/.scratch
fi

issues=$scratch/$slug/issues
if [ ! -d "$issues" ]; then
  echo "error: no tickets at $issues" >&2
  exit 2
fi

# trim <value>: strips surrounding whitespace.
trim() {
  local v=$1
  v=${v#"${v%%[![:space:]]*}"}
  v=${v%"${v##*[![:space:]]}"}
  printf '%s' "$v"
}

ready_nums=()
ready_paths=()   # one entry per ready ticket: its paths joined by TAB
for file in "$issues"/*.md; do
  [ -e "$file" ] || continue
  base=$(basename "$file")
  num=${base%%-*}
  case "$num" in
    ''|*[!0-9]*) num=$base ;;
  esac

  status=""
  touches=""
  have_touches=0
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$'\r'}
    if [ -z "$status" ] && [[ $line =~ ^\*{0,2}Status:\*{0,2}[[:space:]]*(.*)$ ]]; then
      status=${BASH_REMATCH[1]}
      status=${status%\*\*}
      status=$(trim "$status")
      status=${status%% *}
    fi
    if [ "$have_touches" -eq 0 ] && [[ $line =~ ^\*{0,2}Touches:\*{0,2}[[:space:]]*(.*)$ ]]; then
      touches=${BASH_REMATCH[1]}
      have_touches=1
    fi
  done < "$file"

  [ "$status" = "ready-for-agent" ] || continue

  paths=""
  IFS=',' read -ra parts <<< "$touches"
  for part in ${parts[@]+"${parts[@]}"}; do
    p=${part//\`/}
    p=$(trim "$p")
    p=${p//\\//}
    p=${p#./}
    p=${p%/}
    [ -n "$p" ] || continue
    [ "$p" = "none" ] && continue
    paths="${paths:+$paths$'\t'}$p"
  done
  if [ -z "$paths" ]; then
    echo "warning: ticket $num is ready-for-agent but has no Touches line" >&2
  fi
  ready_nums+=("$num")
  ready_paths+=("$paths")
done

# overlaps <a> <b>: prints the shared path when the two paths overlap.
overlaps() {
  if [ "$1" = "$2" ]; then
    printf '%s' "$1"
  elif [[ $2 == "$1"/* ]]; then
    printf '%s' "$1"
  elif [[ $1 == "$2"/* ]]; then
    printf '%s' "$2"
  fi
}

pairs=0
count=${#ready_nums[@]}
for ((i = 0; i < count; i++)); do
  for ((j = i + 1; j < count; j++)); do
    shared=()
    IFS=$'\t' read -ra list_a <<< "${ready_paths[i]}"
    IFS=$'\t' read -ra list_b <<< "${ready_paths[j]}"
    for a in ${list_a[@]+"${list_a[@]}"}; do
      for b in ${list_b[@]+"${list_b[@]}"}; do
        hit=$(overlaps "$a" "$b")
        if [ -n "$hit" ]; then
          seen=0
          for s in ${shared[@]+"${shared[@]}"}; do
            [ "$s" = "$hit" ] && seen=1
          done
          [ "$seen" -eq 0 ] && shared+=("$hit")
        fi
      done
    done
    if [ "${#shared[@]}" -gt 0 ]; then
      pairs=$((pairs + 1))
      joined=$(IFS=', '; printf '%s' "${shared[*]}")
      echo "${ready_nums[i]} <-> ${ready_nums[j]}: $joined"
    fi
  done
done

echo "ticket overlap: $pairs overlapping pair(s) among $count ready-for-agent ticket(s) in $slug"
[ "$pairs" -eq 0 ]
