"""How often search brought every entry a building task needs, and how the raw replies scored: found.py <run label>..."""
import statistics, sys
from llm import RESEARCH, read_jsonl

for label in sys.argv[1:]:
    rows = {}
    for run in sorted((RESEARCH / "bench/runs" / label).glob("*/records.jsonl")):
        for r in read_jsonl(run):
            kind = "700" if "quellan" in r["world"] else "300" if "verrin" in r["world"] else "big"
            rows.setdefault((r["model"], kind), []).append(r)
    for (model, kind), rs in rows.items():
        found = [set(r["question"]["needs"]) <= set(r["context"]) for r in rs]
        right = [not r["failures"] and not r.get("error") for r in rs]
        print(f"{label:14} {model:7} {kind:4} {len(rs):3} tasks: found {sum(found)} ({sum(found) / len(rs):.0%}), right {sum(right)} ({sum(a and b for a, b in zip(found, right))} of the found), "
              f"entries {statistics.median(len(r['context']) for r in rs)}, tokens {statistics.median(r.get('tokens') or 0 for r in rs)}, errors {sum(bool(r.get('error')) for r in rs)}, slowest {max(r['ms'] for r in rs) / 1000:.1f} s")
