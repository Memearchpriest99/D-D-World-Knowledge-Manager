#!/usr/bin/env bash
# to_gguf.sh <adapter folder> <name>: joins the LoRA with its base and writes <research>/<name>-Q4_K_M.gguf
set -euo pipefail
. "$HOME/dmopt/venv/bin/activate"
R=/mnt/c/Users/guych/dm-world-ai/research; L="$HOME/dmopt/llama.cpp"
[ -d "$L" ] || git clone -q --depth 1 --branch b12900 https://github.com/ggml-org/llama.cpp "$L"
[ -x "$L/build/bin/llama-quantize" ] || { cmake -S "$L" -B "$L/build" -DGGML_CUDA=OFF -DLLAMA_CURL=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null; cmake --build "$L/build" -j 12 --target llama-quantize >/dev/null; }
[ $# -eq 0 ] && exit 0
T="$HOME/dmopt/merged/$2"; mkdir -p "$T"
python - "$1" "$T" <<'P'
import sys, shutil, glob, os, torch
from peft import PeftModel, PeftConfig
from transformers import AutoModelForImageTextToText
base = PeftConfig.from_pretrained(sys.argv[1]).base_model_name_or_path
model = AutoModelForImageTextToText.from_pretrained(base, dtype=torch.bfloat16)
# The adapter was made on the text model alone; its parts sit under `language_model` in the whole one.
import json, safetensors.torch as st
from pathlib import Path
cfg = json.load(open(f"{sys.argv[1]}/adapter_config.json")); scale = cfg["lora_alpha"] / cfg["r"]
w = st.load_file(f"{sys.argv[1]}/adapter_model.safetensors"); named = dict(model.named_modules()); done = 0
for key in [k for k in w if k.endswith("lora_A.weight")]:
    path = key.removeprefix("base_model.model.").removesuffix(".lora_A.weight").removeprefix("model.")
    found = [m for n, m in named.items() if n.endswith("language_model." + path)]
    assert len(found) == 1, (path, len(found))
    a, b = w[key].float().cuda(), w[key.replace("lora_A", "lora_B")].float().cuda()
    found[0].weight.data = (found[0].weight.data.float().cuda() + scale * (b @ a)).to(torch.bfloat16).cpu(); done += 1
assert done * 2 == len(w), (done, len(w))
print("joined", done, "layers")
model.save_pretrained(sys.argv[2])
from huggingface_hub import hf_hub_download
source = os.path.dirname(hf_hub_download(base, "config.json", local_files_only=True))
for f in glob.glob(source + "/*"):
    if not f.endswith((".safetensors", "index.json", "config.json")) or f.endswith(("tokenizer_config.json", "preprocessor_config.json")):
        shutil.copy(f, sys.argv[2])
P
python "$L/convert_hf_to_gguf.py" "$T" --outtype bf16 --outfile "$HOME/dmopt/$2-bf16.gguf" 2>&1 | tail -2
"$L/build/bin/llama-quantize" "$HOME/dmopt/$2-bf16.gguf" "$R/$2-Q4_K_M.gguf" Q4_K_M 12 2>&1 | tail -2
rm -rf "$T" "$HOME/dmopt/$2-bf16.gguf"; ls -la "$R/$2-Q4_K_M.gguf"
