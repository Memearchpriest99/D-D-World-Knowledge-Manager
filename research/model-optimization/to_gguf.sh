#!/usr/bin/env bash
# to_gguf.sh <adapter folder> <name>: joins the LoRA with its base and writes <research>/<name>-Q4_K_M.gguf
set -euo pipefail
. "$HOME/dmopt/venv/bin/activate"
H="$(cd "$(dirname "$0")" && pwd)"; R="${DM_RESEARCH:-$(cut -d/ -f1-5 <<<"$H")/dm-world-ai/research}"; L="$HOME/dmopt/llama.cpp"
[ -d "$L" ] || git clone -q --depth 1 --branch b12900 https://github.com/ggml-org/llama.cpp "$L"
[ -x "$L/build/bin/llama-quantize" ] || { cmake -S "$L" -B "$L/build" -DGGML_CUDA=OFF -DLLAMA_CURL=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null; cmake --build "$L/build" -j 12 --target llama-quantize >/dev/null; }
export HF_HUB_OFFLINE=1
[ $# -eq 0 ] && exit 0
T="$HOME/dmopt/merged/$2"; mkdir -p "$T"
python - "$1" "$T" <<'P'
# Joins file by file on the disk, so that a model larger than the memory can be joined.
import glob, json, os, shutil, sys, torch
from safetensors import safe_open
from safetensors.torch import load_file, save_file
from huggingface_hub import hf_hub_download
cfg = json.load(open(f"{sys.argv[1]}/adapter_config.json"))
source = os.path.dirname(hf_hub_download(cfg["base_model_name_or_path"], "config.json", local_files_only=True))
w, scale, done = load_file(f"{sys.argv[1]}/adapter_model.safetensors"), cfg["lora_alpha"] / cfg["r"], 0
# The adapter was made on the text model alone; its parts sit under `language_model` in the files.
pairs = {k.removeprefix("base_model.model.model.").removesuffix(".lora_A.weight"): k for k in w if k.endswith("lora_A.weight")}
for f in glob.glob(source + "/*"):
    if not f.endswith(".safetensors"):
        shutil.copy(f, sys.argv[2])
        continue
    out = {}
    with safe_open(f, "pt") as tensors:
        for name in tensors.keys():
            t = tensors.get_tensor(name)
            key = pairs.get(name.removeprefix("model.language_model.").removesuffix(".weight"))
            if key and name.startswith("model.language_model."):
                a, b = w[key].float().cuda(), w[key.replace("lora_A", "lora_B")].float().cuda()
                t = (t.float().cuda() + scale * (b @ a)).to(torch.bfloat16).cpu(); done += 1
            out[name] = t.contiguous()
    save_file(out, f"{sys.argv[2]}/{os.path.basename(f)}", metadata={"format": "pt"})
assert done == len(pairs), (done, len(pairs))
print("joined", done, "layers")
P
python "$L/convert_hf_to_gguf.py" "$T" --outtype bf16 --outfile "$HOME/dmopt/$2-bf16.gguf" 2>&1 | tail -2
"$L/build/bin/llama-quantize" "$HOME/dmopt/$2-bf16.gguf" "$R/$2-Q4_K_M.gguf" Q4_K_M 12 2>&1 | tail -2
rm -rf "$T" "$HOME/dmopt/$2-bf16.gguf"; ls -la "$R/$2-Q4_K_M.gguf"
