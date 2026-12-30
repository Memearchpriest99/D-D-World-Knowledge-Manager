#!/usr/bin/env bash
# fetch_base.sh [repository]: downloads a model's trainable weights into the Linux environment.
set -euo pipefail
. "$HOME/dmopt/venv/bin/activate"
python - "${1:-Qwen/Qwen3.5-2B}" <<'P'
import sys
from huggingface_hub import snapshot_download, model_info
i = model_info(sys.argv[1]); print(i.sha, i.card_data.license if i.card_data else None)
print(snapshot_download(sys.argv[1], allow_patterns=["*.json","*.safetensors","*.txt","*.jinja","LICENSE"]))
P
