#!/usr/bin/env bash
# Exits 1 when a ticket is "Review: required" and its ## Answer has no line starting
# "Review result:", so the review is recorded before the ticket is set resolved. Exit 0 otherwise.
# Usage: scripts/ticket-review-gate.sh <ticket-file>
#   "Review: required" is read from the ticket header (the lines before the first "## "
#   heading), in either the bold "**Review:**" or the plain form, as docs/agents/issue-tracker.md
#   describes. The result line is read only inside the "## Answer" section, from its heading
#   to the next "## " heading. "Review result:" must start the line.
#   Exit 0 when the ticket is not required or the result is recorded, 1 when it is missing,
#   2 on usage or a missing file.
set -euo pipefail

usage() {
  echo "usage: scripts/ticket-review-gate.sh <ticket-file>" >&2
  exit 2
}

if [ $# -ne 1 ] || [ -z "$1" ]; then
  usage
fi
file=$1
if [ ! -f "$file" ]; then
  echo "error: no ticket file at $file" >&2
  exit 2
fi

required=0
has_result=0
in_header=1
in_answer=0
while IFS= read -r line || [ -n "$line" ]; do
  line=${line%$'\r'}
  if [[ $line == "## "* ]]; then
    in_header=0
    in_answer=0
    if [[ $line == "## Answer"* ]]; then
      in_answer=1
    fi
    continue
  fi
  if [ "$in_header" -eq 1 ] && [[ $line =~ ^\*{0,2}Review:\*{0,2}[[:space:]]*required([[:space:]*]|$) ]]; then
    required=1
  fi
  if [ "$in_answer" -eq 1 ] && [[ $line == "Review result:"* ]]; then
    has_result=1
  fi
done < "$file"

if [ "$required" -eq 1 ] && [ "$has_result" -eq 0 ]; then
  echo "review gate: $file is Review: required but its ## Answer has no line starting 'Review result:'" >&2
  echo "review gate: run the review, fix its findings, then record the result before setting resolved" >&2
  exit 1
fi
exit 0
