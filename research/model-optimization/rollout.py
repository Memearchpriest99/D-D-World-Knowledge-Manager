"""One round of sampling for GRPO, or a score on generated tasks.

Sample:  rollout.py <gguf> --data data/sft.jsonl --tasks 700 --samples 8 --out data/rollouts.jsonl --seed 1
Score:   rollout.py <gguf> --data data/dev.jsonl --samples 1 --temperature 0

Each reply gets the reward half correct, half nothing invented: DM_Score for a single reply (ADR 0038). The advantage is the
reward less its group's mean over the group's spread. A group whose replies all score the same teaches nothing and is left out.
"""
import argparse, json, random, statistics, time
from collections import defaultdict
from assemble import DATA, judge
from llm import Server, ask_all, read_jsonl

p = argparse.ArgumentParser()
p.add_argument("model")
p.add_argument("--data", default=str(DATA / "dev.jsonl"))
p.add_argument("--tasks", type=int, default=0)
p.add_argument("--samples", type=int, default=1)
p.add_argument("--temperature", type=float, default=0.0)
p.add_argument("--slots", type=int, default=8)
p.add_argument("--seed", type=int, default=1)
p.add_argument("--port", type=int, default=8141)
p.add_argument("--out", default="")
a = p.parse_args()

rows = read_jsonl(a.data)
random.Random(a.seed).shuffle(rows)
rows = rows[:a.tasks or None]
raw = DATA / "rollout-raw.jsonl"
raw.unlink(missing_ok=True)
jobs = [{"id": str(n), "messages": r["messages"], "schema": r["schema"], "max_tokens": min(r["maxTokens"], 700), "temperature": a.temperature,
         "seed": a.seed * 1000, **({"n": a.samples} if a.samples > 1 else {})} for n, r in enumerate(rows)]  # one prompt, read once for all its samples
started = time.time()
with Server(a.model, slots=a.slots, context=4096, port=a.port) as server:
    replies = {f"{n}/{k}": text for n, got in ask_all(server, jobs, raw).items() for k, text in enumerate(got if isinstance(got, list) else [got])}
sampled = time.time() - started
lines, order = [], []
for n, r in enumerate(rows):
    for k in range(a.samples):
        if f"{n}/{k}" in replies:
            order.append((n, k))
            lines.append({"world": r["world"], "id": r["id"], "context": r["context"], "reply": replies[f"{n}/{k}"]})
marks = judge(sorted({r["world"] for r in rows}), lines)
print(f"sampled in {sampled:.0f} s, judged in {time.time() - started - sampled:.0f} s")

groups, by_kind = defaultdict(list), defaultdict(list)
for (n, k), line, m in zip(order, lines, marks):
    reward = 0.5 * bool(m["correct"]) + 0.5 * (not m["invented"])
    groups[n].append((reward, line["reply"]))
    by_kind[rows[n]["kind"]].append((bool(m["correct"]), bool(m["invented"])))
QUESTION = {"direct", "relationship", "chain", "time", "list", "rumor", "secret", "unanswerable", "membership"}
for name, kinds in (("building", set(by_kind) - QUESTION), ("answering", set(by_kind) & QUESTION)):
    both = [x for k in kinds for x in by_kind[k]]
    if both:
        right, wrong = (sum(x[i] for x in both) / len(both) for i in (0, 1))
        print(f"{name}: {len(both)} replies, correct {right:.1%}, invented {wrong:.1%}, DM_Score {(right + 1 - wrong) / 2:.3f}")
        for k in sorted(kinds):
            v = by_kind[k]
            print(f"   {k:14} {sum(x[0] for x in v)}/{len(v)} correct, {sum(x[1] for x in v)} invented")
if a.out:
    used = 0
    with open(a.out, "w", encoding="utf-8") as f:
        for n, group in groups.items():
            rewards = [g[0] for g in group]
            spread = statistics.pstdev(rewards)
            if spread < 1e-6:
                continue
            used += 1
            for reward, reply in group:
                f.write(json.dumps({"messages": rows[n]["messages"], "reply": reply, "advantage": (reward - statistics.mean(rewards)) / (spread + 0.1)}, ensure_ascii=False) + "\n")
    print(used, "groups of", len(groups), "teach something")
