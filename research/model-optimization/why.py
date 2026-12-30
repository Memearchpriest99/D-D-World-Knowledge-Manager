"""Shows the failed replies of a screen: why.py <World folder> <model stem> [question type or 'building']"""
import sys
from pathlib import Path
from assemble import judge
from llm import read_jsonl
from screen import OUT, shown
sys.stdout.reconfigure(encoding="utf-8")
folder, name = Path(sys.argv[1]).as_posix(), sys.argv[2]
rows = read_jsonl(OUT / f"{Path(folder).name}.jsonl")
texts = {r["id"]: r["text"] for r in read_jsonl(OUT / f"{Path(folder).name}--{name}.jsonl")}
marks = judge([folder], [{"world": folder, "id": r["id"], "reply": texts[r["id"]], "context": shown(r)} for r in rows])
for r, m in zip(rows, marks):
    if (not m["correct"] or m["invented"]) and (len(sys.argv) < 4 or (r["type"] == "building") == (sys.argv[3] == "building")):
        print(r["id"], r["type"], "|", r["messages"][-1]["content"].split("\n\n")[-1][:260], "\n    ->", texts[r["id"]][:420], "\n    !!", m["failures"], m["invented"])
