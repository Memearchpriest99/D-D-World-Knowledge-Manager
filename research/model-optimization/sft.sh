#!/usr/bin/env bash
# sft.sh <run name> <data file name> [options of train.py]: trains in WSL and writes <name>-Q4_K_M.gguf
set -euo pipefail
. "$HOME/dmopt/venv/bin/activate"
export HF_HUB_OFFLINE=1 PYTORCH_ALLOC_CONF=expandable_segments:True TOKENIZERS_PARALLELISM=false
H="$(cd "$(dirname "$0")" && pwd)"; R="${DM_RESEARCH:-$(cut -d/ -f1-5 <<<"$H")/dm-world-ai/research}"
N="$1"; D="$2"; shift 2
mkdir -p "$HOME/dmopt/runs"
python "$H/train.py" --data "$R/data/$D" --out "$HOME/dmopt/runs/$N" "$@" 2>&1 | grep --line-buffered -v Warning
[ -n "${NO_GGUF:-}" ] || bash "$H/to_gguf.sh" "$HOME/dmopt/runs/$N" "$N"
