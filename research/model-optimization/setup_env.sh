#!/usr/bin/env bash
# Makes the Linux (WSL) training environment in ~/dmopt/venv.
set -euo pipefail
mkdir -p "$HOME/dmopt"; cd "$HOME/dmopt"
export PATH="$HOME/.local/bin:$PATH"
command -v uv >/dev/null || python3 -m pip install --user --break-system-packages -q uv
[ -d venv ] || uv venv -q -p 3.12 venv
. venv/bin/activate
uv pip install -q unsloth trl peft datasets gguf hf_transfer
python - <<'P'
import torch, importlib.metadata as m
print("torch", torch.__version__, torch.cuda.is_available(), torch.cuda.get_device_name(0), torch.cuda.is_bf16_supported())
for p in ("unsloth","trl","transformers","peft","bitsandbytes","triton","datasets"):
    try: print(p, m.version(p))
    except Exception as e: print(p, "missing")
P
