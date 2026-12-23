#!/usr/bin/env bash
# Prints every ticket's number, title, status, Blocked by and Touches, read from
# .scratch/<slug>/issues/*.md (every spec when no slug is given).
# Usage: scripts/ticket-status.sh [slug] [--frontier] [--json]
#   --frontier  lists only startable tickets: status ready-for-agent and every ticket
#               named in Blocked by is resolved.
#   --json      prints the same data as a JSON array on stdout (no summary line).
#   Reads both header formats (docs/agents/issue-tracker.md): the bold "**Status:**"
#   line, and the older plain "Status:" line with no Blocked by line. A ticket with no
#   Status line prints "unknown" and is counted. A Blocked by item counts only when it
#   starts with a ticket number ("01", "H01"); prose such as "Phase 3 merged to main" is
#   not a ticket reference and is not counted.
#   "Review: required" in the header (the lines before the first "## " heading) is shown
#   as "Review: required" under the ticket, and as "review_required" in --json. The review
#   gate (scripts/ticket-review-gate.sh) enforces it.
#   A cycle in Blocked by is reported on stderr and not followed; no ticket on it is
#   startable. Exit 0 when it ran, 2 on usage or a missing folder.
#   SCRATCH_DIR overrides the .scratch folder (the tests use this); by default it is the
#   .scratch of the main checkout, since .scratch is gitignored and absent from worktrees.
set -euo pipefail

usage() {
  echo "usage: scripts/ticket-status.sh [slug] [--frontier] [--json]" >&2
  exit 2
}

slug=""
have_slug=0
frontier=0
json=0
for arg in "$@"; do
  case "$arg" in
    --frontier) frontier=1 ;;
    --json) json=1 ;;
    -*) usage ;;
    *)
      [ "$have_slug" -eq 0 ] || usage
      have_slug=1
      slug=$arg
      ;;
  esac
done
if [ "$have_slug" -eq 1 ]; then
  case "$slug" in
    ''|*[!A-Za-z0-9._-]*|-*)
      echo "error: slug may use only letters, digits, dot, dash and underscore" >&2
      exit 2
      ;;
  esac
fi

if [ -n "${SCRATCH_DIR:-}" ]; then
  scratch=$SCRATCH_DIR
else
  common=$(git rev-parse --git-common-dir)
  scratch=$(cd "$common/.." && pwd)/.scratch
fi
if [ ! -d "$scratch" ]; then
  echo "error: no .scratch folder at $scratch" >&2
  exit 2
fi

issue_dirs=()
if [ "$have_slug" -eq 1 ]; then
  if [ ! -d "$scratch/$slug/issues" ]; then
    echo "error: no tickets at $scratch/$slug/issues" >&2
    exit 2
  fi
  issue_dirs+=("$scratch/$slug/issues")
else
  for dir in "$scratch"/*/issues; do
    if [ -d "$dir" ]; then
      issue_dirs+=("$dir")
    fi
  done
fi

# trim <value>: sets TRIMMED to the value without surrounding whitespace.
trim() {
  local v=$1
  v=${v#"${v%%[![:space:]]*}"}
  v=${v%"${v##*[![:space:]]}"}
  TRIMMED=$v
}

# norm <id> <var>: sets <var> to the ticket number with leading zeros dropped, so 01 and 1
# match. Other ids (H01) are kept as written.
norm() {
  if [[ $1 =~ ^[0-9]+$ ]]; then
    printf -v "$2" '%d' "$((10#$1))"
  else
    printf -v "$2" '%s' "$1"
  fi
}

# json_str <value>: sets JSON to the value as a quoted JSON string.
json_str() {
  local s=$1
  s=${s//\\/'\\'}
  s=${s//\"/'\"'}
  s=${s//$'\t'/'\t'}
  JSON="\"$s\""
}

tab=$'\t'
t_spec=()
t_num=()
t_key=()
t_title=()
t_status=()
t_blockers=()   # blocker ticket numbers as written, space separated
t_touches=()    # touched paths, tab separated
t_review=()     # 1 when the header says Review: required, else 0
declare -A index=()   # "spec/number" -> ticket index

for dir in ${issue_dirs[@]+"${issue_dirs[@]}"}; do
  spec=${dir%/issues}
  spec=${spec##*/}
  for file in "$dir"/*.md; do
    [ -e "$file" ] || continue
    base=${file##*/}
    num=${base%.md}
    num=${num%%-*}

    title=""; have_title=0
    status=""; have_status=0
    blocked=""; have_blocked=0
    touches=""; have_touches=0
    review=0; in_header=1
    while IFS= read -r line || [ -n "$line" ]; do
      line=${line%$'\r'}
      if [[ $line == "## "* ]]; then
        in_header=0
      fi
      if [ "$in_header" -eq 1 ] && [[ $line =~ ^\*{0,2}Review:\*{0,2}[[:space:]]*required([[:space:]*]|$) ]]; then
        review=1
      fi
      if [ "$have_title" -eq 0 ] && [[ $line == "# "* ]]; then
        title=${line#"# "}
        have_title=1
      fi
      if [ "$have_status" -eq 0 ] && [[ $line =~ ^\*{0,2}Status:\*{0,2}[[:space:]]*(.*)$ ]]; then
        status=${BASH_REMATCH[1]}
        have_status=1
      fi
      if [ "$have_blocked" -eq 0 ] && [[ $line =~ ^\*{0,2}Blocked[[:space:]]by:\*{0,2}[[:space:]]*(.*)$ ]]; then
        blocked=${BASH_REMATCH[1]}
        have_blocked=1
      fi
      if [ "$have_touches" -eq 0 ] && [[ $line =~ ^\*{0,2}Touches:\*{0,2}[[:space:]]*(.*)$ ]]; then
        touches=${BASH_REMATCH[1]}
        have_touches=1
      fi
    done < "$file"

    # Status: the first word, so "resolved (merged on ...)" reads as resolved.
    trim "$status"; status=$TRIMMED
    status=${status%\*\*}
    status=${status%%[[:space:]]*}
    if [ -z "$status" ]; then
      status=unknown
    fi

    # Title: without the "NN:" prefix, which is shown as the number.
    trim "$title"; title=$TRIMMED
    if [[ $title == "$num:"* ]]; then
      title=${title#"$num:"}
      trim "$title"; title=$TRIMMED
    fi

    # Blocked by: drop parenthetical notes, then take each comma or semicolon item that
    # starts with a ticket number.
    v=$blocked
    while [[ $v == *"("*")"* ]]; do
      pre=${v%%"("*}
      rest=${v#*"("}
      post=${rest#*")"}
      v="$pre $post"
    done
    ids=""
    IFS=',;' read -ra parts <<< "$v" || true
    for part in ${parts[@]+"${parts[@]}"}; do
      if [[ $part =~ ^[[:space:]]*(H?[0-9]+)([[:space:].]|$) ]]; then
        id=${BASH_REMATCH[1]}
        case " $ids " in
          *" $id "*) ;;
          *) ids="${ids:+$ids }$id" ;;
        esac
      fi
    done

    # Touches: backticks and whitespace stripped; "none" and empty items dropped.
    tlist=""
    IFS=',' read -ra tparts <<< "$touches" || true
    for part in ${tparts[@]+"${tparts[@]}"}; do
      p=${part//\`/}
      trim "$p"; p=$TRIMMED
      if [ -z "$p" ] || [ "$p" = "none" ]; then
        continue
      fi
      tlist="${tlist:+$tlist$tab}$p"
    done

    norm "$num" nkey
    key="$spec/$nkey"
    i=${#t_key[@]}
    t_spec+=("$spec")
    t_num+=("$num")
    t_key+=("$key")
    t_title+=("$title")
    t_status+=("$status")
    t_blockers+=("$ids")
    t_touches+=("$tlist")
    t_review+=("$review")
    index[$key]=$i
  done
done

total=${#t_key[@]}

# A ticket is startable when it is ready-for-agent and every ticket it names is resolved.
t_startable=()
for ((i = 0; i < total; i++)); do
  ok=0
  if [ "${t_status[i]}" = "ready-for-agent" ]; then
    ok=1
    for id in ${t_blockers[i]}; do
      norm "$id" bnum
      bkey="${t_spec[i]}/$bnum"
      if [ -z "${index[$bkey]+x}" ]; then
        ok=0
      elif [ "${t_status[${index[$bkey]}]}" != "resolved" ]; then
        ok=0
      fi
    done
  fi
  t_startable+=("$ok")
done

# Cycles: a depth-first walk along Blocked by. A ticket already on the walk is a cycle,
# which is reported and not followed.
t_cycle=()
for ((i = 0; i < total; i++)); do
  t_cycle+=(0)
done
declare -A state=()   # ticket index -> 1 while on the walk, 2 once finished
path=()

visit() {
  local i=$1 p bi start cycle_text id bnum bkey
  state[$i]=1
  path+=("$i")
  for id in ${t_blockers[i]}; do
    norm "$id" bnum
    bkey="${t_spec[i]}/$bnum"
    if [ -z "${index[$bkey]+x}" ]; then
      continue
    fi
    bi=${index[$bkey]}
    case "${state[$bi]:-0}" in
      0) visit "$bi" ;;
      1)
        start=0
        for ((p = 0; p < ${#path[@]}; p++)); do
          if [ "${path[p]}" = "$bi" ]; then
            start=$p
          fi
        done
        cycle_text=""
        for ((p = start; p < ${#path[@]}; p++)); do
          t_cycle[${path[p]}]=1
          cycle_text="$cycle_text${t_spec[${path[p]}]}/${t_num[${path[p]}]} -> "
        done
        echo "warning: Blocked by cycle: ${cycle_text}${t_spec[bi]}/${t_num[bi]} (not followed)" >&2
        ;;
    esac
  done
  unset 'path[-1]'
  state[$i]=2
}

for ((i = 0; i < total; i++)); do
  if [ "${state[$i]:-0}" = 0 ]; then
    visit "$i"
  fi
done

unknown=0
startable_count=0
cycle_count=0
for ((i = 0; i < total; i++)); do
  if [ "${t_status[i]}" = "unknown" ]; then
    unknown=$((unknown + 1))
  fi
  if [ "${t_startable[i]}" = 1 ]; then
    startable_count=$((startable_count + 1))
  fi
  if [ "${t_cycle[i]}" = 1 ]; then
    cycle_count=$((cycle_count + 1))
  fi
done

if [ "$json" -eq 1 ]; then
  printf '[\n'
  first=1
  for ((i = 0; i < total; i++)); do
    if [ "$frontier" -eq 1 ] && [ "${t_startable[i]}" != 1 ]; then
      continue
    fi
    if [ "$first" -eq 0 ]; then
      printf ',\n'
    fi
    first=0
    json_str "${t_spec[i]}"; f_spec=$JSON
    json_str "${t_num[i]}"; f_num=$JSON
    json_str "${t_title[i]}"; f_title=$JSON
    json_str "${t_status[i]}"; f_status=$JSON
    f_blocked=""
    for id in ${t_blockers[i]}; do
      json_str "$id"
      f_blocked="${f_blocked:+$f_blocked,}$JSON"
    done
    f_touches=""
    IFS=$'\t' read -ra tl <<< "${t_touches[i]}" || true
    for p in ${tl[@]+"${tl[@]}"}; do
      json_str "$p"
      f_touches="${f_touches:+$f_touches,}$JSON"
    done
    flag_start=false
    [ "${t_startable[i]}" = 1 ] && flag_start=true
    flag_cycle=false
    [ "${t_cycle[i]}" = 1 ] && flag_cycle=true
    flag_review=false
    [ "${t_review[i]}" = 1 ] && flag_review=true
    printf '{"spec":%s,"number":%s,"title":%s,"status":%s,"blocked_by":[%s],"touches":[%s],"startable":%s,"cycle":%s,"review_required":%s}' \
      "$f_spec" "$f_num" "$f_title" "$f_status" "$f_blocked" "$f_touches" "$flag_start" "$flag_cycle" "$flag_review"
  done
  printf '\n]\n'
  exit 0
fi

for ((i = 0; i < total; i++)); do
  if [ "$frontier" -eq 1 ] && [ "${t_startable[i]}" != 1 ]; then
    continue
  fi
  blocked_text=""
  for id in ${t_blockers[i]}; do
    blocked_text="${blocked_text:+$blocked_text, }$id"
  done
  blocked_text=${blocked_text:-none}
  IFS=$'\t' read -ra tl <<< "${t_touches[i]}" || true
  touches_text=""
  for p in ${tl[@]+"${tl[@]}"}; do
    touches_text="${touches_text:+$touches_text, }$p"
  done
  touches_text=${touches_text:--}
  printf '%s/%s  %s  %s\n' "${t_spec[i]}" "${t_num[i]}" "${t_status[i]}" "${t_title[i]}"
  printf '    blocked by: %s\n' "$blocked_text"
  printf '    touches: %s\n' "$touches_text"
  if [ "${t_review[i]}" = 1 ]; then
    printf '    Review: required\n'
  fi
done

echo "ticket status: $total ticket(s), $unknown unknown, $startable_count startable, $cycle_count in a cycle"
