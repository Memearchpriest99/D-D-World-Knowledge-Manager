#!/usr/bin/env bash
# Fails when a commit in <base>..HEAD lacks the project trailer, merge commits included.
# The trailer must be an exact line of the commit message (Claude Sonnet 5.5, see
# docs/agents/implementer.md). Commits with a different model name fail too.
# Agents commit under the DM's own git identity, so the author cannot tell them from a hand-written commit:
# a commit with the exact line "Authored-By: human" is exempt, unless it also names a Claude model in a
# Co-Authored-By line (a wrong-model trailer still fails). CHECK_TRAILER overrides the expected trailer
# (default: the Sonnet 5.5 line below).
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

TRAILER=${CHECK_TRAILER:-'Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>'}
HUMAN='Authored-By: human'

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
  if grep -qxF -- "$TRAILER" <<<"$body"; then
    continue
  fi
  # A commit written by hand: the line "Authored-By: human" exempts it, unless it names a Claude model.
  if grep -qxF -- "$HUMAN" <<<"$body" && ! grep -q '^Co-Authored-By: Claude ' <<<"$body"; then
    continue
  fi
  offenders+=("$short $subject")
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
echo "A commit written by hand instead: put the line '$HUMAN' in its message (no Claude trailer on it)."
exit 1
