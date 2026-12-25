#!/usr/bin/env bash
# Downloads the trainable weights of the Small model into the Linux environment.
set -euo pipefail
. "$HOME/dmopt/venv/bin/activate"
python - <<'P'
from huggingface_hub import snapshot_download, model_info
i = model_info("Qwen/Qwen3.5-2B"); print(i.sha, i.card_data.license if i.card_data else None)
print(snapshot_download("Qwen/Qwen3.5-2B", revision=i.sha, allow_patterns=["*.json","*.safetensors","*.txt","*.jinja","LICENSE","merges*","vocab*"]))
P
