"""A quick score of models on benchmark Worlds: Facts supplied, one call, the building aids that only change the prompt.
Not the official run (no search, no second calls, no thinking), but the same prompts and the same judge, in parallel.

Usage: screen.py <World folder> <model name or gguf>... Keeps the replies in bench/screen/.
"""
import json, re, subprocess, sys, time
from collections import defaultdict
from pathlib import Path
from assemble import BENCH, judge
from llm import RESEARCH, Server, ask_all, read_jsonl

OUT = RESEARCH / "bench/screen"


def shown(request):
    """The keys of the entries in the prompt, which the judge needs: a name that is in no entry counts as invented."""
    key = {str(v): k for k, v in request["ids"].items()}
    return [key[n] for n in re.findall(r"^\[(\d+)\] ", request["messages"][-1]["content"], re.M) if n in key]


def score(marks):
    right, wrong = sum(m["correct"] for m in marks), sum(bool(m["invented"]) for m in marks)
    n = len(marks)
    return f"{right}/{n} correct, {wrong} invented, DM_Score {(right / n + 1 - wrong / n) / 2:.3f}"


def main(folder, models):
    folder = Path(folder).as_posix()
    OUT.mkdir(parents=True, exist_ok=True)
    requests = OUT / f"{Path(folder).name}.jsonl"
    done = subprocess.run([str(BENCH), "requests", folder, "--out", str(requests), "--aids", "examples,names"], capture_output=True, text=True)
    if done.returncode:
        sys.exit(done.stderr[-2000:])
    rows = read_jsonl(requests)
    for model in models:
        name, started = Path(model).stem, time.time()
        jobs = [{"id": r["id"], "messages": r["messages"], "schema": r["schema"], "max_tokens": min(r["maxTokens"], 800)} for r in rows]
        replies = OUT / f"{Path(folder).name}--{name}.jsonl"
        big = "9B" in str(model) or "9b" in str(model)
        known = {r["id"]: r["text"] for r in read_jsonl(replies)}
        if len(known) == len(jobs):
            texts = known
        else:
          with Server(model, slots=4 if big else 6, context=4096, port=8143) as server:
              texts = ask_all(server, jobs, replies)
        ids = [r for r in rows if r["id"] in texts]
        marks = judge([folder], [{"world": folder, "id": r["id"], "reply": texts[r["id"]], "context": shown(r)} for r in ids])
        parts = defaultdict(list)
        for r, m in zip(ids, marks):
            parts["building" if r["type"] == "building" else "answering"].append(m)
        print(f"## {name} on {Path(folder).name} ({time.time() - started:.0f} s)")
        for part, m in sorted(parts.items()):
            print(f"   {part}: {score(m)}", flush=True)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2:])
