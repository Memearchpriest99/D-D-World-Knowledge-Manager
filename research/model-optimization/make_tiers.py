"""Writes the research tier file (one tier per model, with a large made-up memory limit) and links the files into the models
folder the benchmark looks in. Usage: make_tiers.py [name=file.gguf ...] for trained models."""
import hashlib, json, os, subprocess, sys
from pathlib import Path
from llm import MODELS, RESEARCH

FOLDER = RESEARCH / "bench"
APP = RESEARCH.parent
GIB = 2 ** 30


def digest(path):
    known = FOLDER / "digests.json"
    saved = json.loads(known.read_text()) if known.exists() else {}
    key = f"{path.name}/{path.stat().st_size}/{path.stat().st_mtime_ns}"
    if key not in saved:
        h = hashlib.sha256()
        with path.open("rb") as f:
            while block := f.read(1 << 24):
                h.update(block)
        saved[key] = h.hexdigest()
        known.write_text(json.dumps(saved))
    return saved[key]


def main(extra):
    (FOLDER / "models").mkdir(parents=True, exist_ok=True)
    source = json.loads((Path(__file__).resolve().parents[2] / "data/ai/model-tiers.json").read_text(encoding="utf-8"))
    cuda = next(b for b in source["backends"] if b["id"] == "cuda")
    embedding = cuda["tiers"][0]["embedding"]
    files = {"qwen2b": APP / "models/Qwen_Qwen3.5-2B-Q4_K_M.gguf", "qwen4b": APP / "models/Qwen_Qwen3.5-4B-Q4_K_M.gguf", **MODELS,
             **{k: RESEARCH / v for k, v in extra.items()}}
    models = [m for m in source["models"] if m["id"] == embedding]
    tiers, measured = [], {embedding: cuda["measured"][embedding]}
    for name, path in files.items():
        if not path.exists():
            continue
        link = FOLDER / "models" / path.name
        if not link.exists():
            os.link(path, link)
        size = path.stat().st_size
        models.append({"id": f"{name}-q4", "role": "generation", "family": name, "parameters": "", "quantisation": "Q4_K_M", "file": path.name, "sizeBytes": size,
                       "sha256": digest(path), "licence": "Apache-2.0", "source": "research", "contextLength": 4096, "evaluation": {"passed": 0, "total": 0}})
        measured[f"{name}-q4"] = {"weightsBytes": size, "kvBytes": 0, "computeBytes": 0, "footprintBytes": size, "hostBytes": 0}
        both = size + measured[embedding]["footprintBytes"]
        tiers.append({"id": name, "label": name, "generation": f"{name}-q4", "embedding": embedding, "contextLength": 4096,
                      "pinnedRulesTokens": 512, "footprintBytes": both, "minFreeVramBytes": both})
    link = FOLDER / "models" / models[0]["file"]
    if not link.exists():
        os.link(APP / "models" / models[0]["file"], link)
    source.update(budgetPercent=100, hardCapBytes=64 * GIB, models=models, backends=[{**b, "measured": measured, "tiers": tiers} for b in source["backends"]], note="Research only.")
    (FOLDER / "tiers.json").write_text(json.dumps(source, indent=1), encoding="utf-8")
    print([t["id"] for t in tiers])


main(dict(a.split("=", 1) for a in sys.argv[1:]))
