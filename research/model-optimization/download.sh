#!/usr/bin/env bash
# Downloads the research models and checks each against the sha256 that Hugging Face lists. Safe to run again.
cd "${DM_RESEARCH:-$HOME/dm-world-ai/research}" || exit 1
get() { # repository, file
  want=$(curl -sf -m 30 --retry 5 "https://huggingface.co/api/models/$1/tree/main" | python -I -c "import json,sys;print([y['lfs']['oid'] for y in json.load(sys.stdin) if y['path']=='$2'][0])")
  for _ in $(seq 40); do
    curl -sSfL -C - --speed-limit 200000 --speed-time 15 -o "$2" "https://huggingface.co/$1/resolve/main/$2" && break
    sleep 2
  done
  have=$(sha256sum "$2" | cut -d' ' -f1)
  [ "$want" = "$have" ] && echo "ok $2 $have" || echo "BAD $2 want $want have $have"
}
get unsloth/Qwen3.5-9B-GGUF Qwen3.5-9B-Q4_K_M.gguf &
get ibm-granite/granite-4.2-3b-GGUF granite-4.2-3b-Q4_K_M.gguf &
get unsloth/gemma-4-E2B-it-GGUF gemma-4-E2B-it-Q4_K_M.gguf &
wait %1
get unsloth/gemma-4-E4B-it-GGUF gemma-4-E4B-it-Q4_K_M.gguf &
wait
