#!/usr/bin/env bash
# official.sh <tier name> <World> <label> <aids or -> [think tokens] [other options of run]: one official run, resumable.
# Full mode; RETRIEVAL changes the search (default titles+edges+budget-2560). Records and report in <research>/bench/runs/<label>/<tier>-<World>.
set -euo pipefail
H="$(cd "$(dirname "$0")" && pwd)"; R="${DM_RESEARCH:-$(cygpath -m "$HOME")/dm-world-ai/research}"
T=$1; W=$2; L=$3; A=$4; K=${5:-0}; shift 5 || shift $#
export DM_AI_REAL=1 WORLD_BENCH_TIERS=$R/bench/tiers.json DM_WORLD_AI_DIR=$R/bench WORLD_BENCH_CACHE=$R/data/world-cache
[ "$K" = 0 ] || export DM_AI_THINK_BUDGET=$K
O="$R/bench/runs/$L/$T-$W"; mkdir -p "$O"
aids=(); [ "$A" = - ] || aids=(--aids "$A")
"$H/../../../../target-model-optimization/release/world-bench.exe" run "${WORLDS:-$H/../../benchmarks/worlds}/$W" --models "$T" --modes full \
  --retrieval "${RETRIEVAL:-titles+edges+budget-2560}" "${aids[@]}" --out "$O" "$@" 2>&1 | tail -3
"$H/../../../../target-model-optimization/release/world-bench.exe" rescore "${WORLDS:-$H/../../benchmarks/worlds}/$W" --out "$O" 2>&1 | tail -1
