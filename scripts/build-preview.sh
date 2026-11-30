#!/usr/bin/env bash
# Build a release preview of the app and put it on the Desktop, replacing older previews.
#
# Usage: scripts/build-preview.sh <label>
#   <label>   what this preview contains, e.g. "Phase 3" -> "DM World Knowledge Graph (Phase 3 preview).exe"
#
# Environment (optional):
#   PREVIEW_DIR     where previews live (default: the Desktop)
#   PREVIEW_SOURCE  copy this .exe instead of building (used by tests)
#
# After the new preview is copied, every OTHER "DM World Knowledge Graph*.exe" in PREVIEW_DIR
# is deleted, so only the newest preview remains. A preview that is running cannot be deleted;
# the script says so and exits non-zero.
set -euo pipefail

label="${1:-}"
if [[ -z "$label" ]]; then
  echo "usage: scripts/build-preview.sh <label>" >&2
  exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
preview_dir="${PREVIEW_DIR:-${USERPROFILE:-$HOME}/Desktop}"
name="DM World Knowledge Graph ($label preview).exe"
target="$preview_dir/$name"

if [[ -n "${PREVIEW_SOURCE:-}" ]]; then
  source_exe="$PREVIEW_SOURCE"
else
  cd "$repo_root"
  npm run check:versions
  npm run build
  npx tauri build --no-bundle
  source_exe="${CARGO_TARGET_DIR:-$repo_root/target}/release/dm-world-app.exe"
fi

[[ -f "$source_exe" ]] || { echo "build output not found: $source_exe" >&2; exit 1; }
mkdir -p "$preview_dir"
cp -f "$source_exe" "$target"
echo "created: $target"

status=0
shopt -s nullglob
for old in "$preview_dir"/"DM World Knowledge Graph"*.exe; do
  [[ "$old" == "$target" ]] && continue
  if rm -f -- "$old" 2>/dev/null && [[ ! -e "$old" ]]; then
    echo "removed old preview: $old"
  else
    echo "could not remove (is it running?): $old" >&2
    status=1
  fi
done
exit "$status"
