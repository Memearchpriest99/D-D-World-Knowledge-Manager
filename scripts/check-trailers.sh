#!/usr/bin/env bash
# Fails when a commit in <base>..HEAD lacks the project trailer, merge commits included.
# The trailer must be an exact line of the commit message (Claude Sonnet 5.5, see
# docs/agents/implementer.md). Commits with a different model name fail too.
#
# base is $INTEGRATION when set, else main. Set INTEGRATION to the integration branch a
# ticket branch is based on: the check then covers only that ticket's own commits, not the
# older history from before the trailer rule. The check is skipped when the current branch
# is main. It runs in the current repository, so it is safe to point at a temporary repo.
#
# Usage: scripts/check-trailers.sh
# Exit 0 when every commit carries the trailer (or the check is skipped), 1 when some do
# not (they are listed with the fix command), 2 when the base does not resolve.
set -euo pipefail

TRAILER='Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>'

branch=$(git symbolic-ref --short -q HEAD || true)
if [ "$branch" = main ]; then
  echo "check-trailers: skipped on main"
  exit 0
fi

base=${INTEGRATION:-main}
if ! git rev-parse --verify -q "$base^{commit}" >/dev/null; then
  echo "check-trailers: base '$base' does not resolve to a commit (set INTEGRATION or create main)" >&2
  exit 2
fi

# One git call for the whole range: each record is separated by 0x1e, its fields by 0x1f.
offenders=()
while IFS= read -r -d $'\x1e' rec || [ -n "$rec" ]; do
  [ -n "$rec" ] || continue
  rec=${rec//$'\r'/}
  rest=${rec#*$'\x1f'}
  short=${rest%%$'\x1f'*}; rest=${rest#*$'\x1f'}
  subject=${rest%%$'\x1f'*}; body=${rest#*$'\x1f'}
  if ! grep -qxF -- "$TRAILER" <<<"$body"; then
    offenders+=("$short $subject")
  fi
done < <(git log --format='%x1e%H%x1f%h%x1f%s%x1f%B' "$base..HEAD")

if [ "${#offenders[@]}" -eq 0 ]; then
  echo "check-trailers: every commit in $base..HEAD carries the trailer"
  exit 0
fi

echo "check-trailers: ${#offenders[@]} commit(s) in $base..HEAD lack the trailer:"
for line in "${offenders[@]}"; do
  echo "  $line"
done
echo "Fix (rewrites history, so check first): add the trailer to the branch's commits with"
echo "  git rebase --rebase-merges --exec 'git -c trailer.ifexists=addIfDifferent commit --amend --no-edit --allow-empty --trailer \"$TRAILER\"' $base"
echo "Trailer line, exact: $TRAILER"
exit 1
