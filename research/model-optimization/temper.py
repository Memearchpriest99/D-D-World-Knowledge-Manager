"""Makes GRPO samples safe to train on: temper.py <rollouts> <out> [anchors]
The first round showed why: pushing away from bad replies broke task types that were fine before. So a bad reply pushes at a
third of the strength, and right replies of every task type are added with a small advantage, to hold what already works."""
import json, random, sys
from collections import defaultdict
from llm import RESEARCH, read_jsonl
D, anchors = RESEARCH / "data", int(sys.argv[3]) if len(sys.argv) > 3 else 500
random.seed(5)
lines = [{**r, "advantage": r["advantage"] * (1 if r["advantage"] > 0 else 0.3)} for r in read_jsonl(D / sys.argv[1])]
kinds = defaultdict(list)
for r in read_jsonl(D / "rl.jsonl"):
    kinds[r["kind"]].append(r)
held = []
while len(held) < anchors:
    for rows in kinds.values():
        if rows:
            r = rows.pop(random.randrange(len(rows)))
            held.append({"messages": r["messages"], "reply": r["reply"], "advantage": 0.5})
lines += held[:anchors]
random.shuffle(lines)
with (D / sys.argv[2]).open("w", encoding="utf-8") as f:
    f.writelines(json.dumps(l, ensure_ascii=False) + "\n" for l in lines)
print(len(lines), "lines,", anchors, "anchors")
