#!/usr/bin/env bash
# grpo_round.sh <from> <to> <rollouts file name>: one GRPO step in WSL from an adapter, then the quick scores.
H="$(cd "$(dirname "$0")" && pwd -W 2>/dev/null || pwd)"; R="${DM_RESEARCH:-$(cygpath -m "$HOME")/dm-world-ai/research}"
L="/mnt/c${H#C:}"
MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu-24.04 -- bash "$L/sft.sh" "$2" "$3" --grpo --epochs 1 --tokens 6500 --longest 3700 --lr ${LR:-3e-5} --kl 0.3 --adapter "~/dmopt/runs/$1" > "$R/$2.log" 2>&1
grep -E "^step|^old|joined|Error" "$R/$2.log" | tail -4
cd "$H" && python screen.py ../../benchmarks/worlds/verrin-reach "$R/$2-Q4_K_M.gguf" | grep -v "tok/s"
python rollout.py "$R/$2-Q4_K_M.gguf" --data "$R/data/devw.jsonl" | grep -v "tok/s"
