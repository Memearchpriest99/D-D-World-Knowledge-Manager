"""Turns data/kept.jsonl into training examples with the benchmark's own prompts, and checks every target with its judge.

Writes data/sft.jsonl (training settings), data/dev.jsonl (settings held back), and the World folders' questions.json.
Usage: assemble.py [settings held back] [aids]
"""
import json, os, random, subprocess, sys
from collections import Counter, defaultdict
from pathlib import Path
from llm import RESEARCH, read_jsonl

DATA = RESEARCH / "data"
BENCH = Path(os.environ.get("DM_BENCH", Path(__file__).resolve().parents[4] / "target-model-optimization/release/world-bench.exe"))
REFUSAL = "I don't have that in your world."


os.environ["WORLD_BENCH_CACHE"] = str(DATA / "world-cache")
(DATA / "world-cache").mkdir(parents=True, exist_ok=True)


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def question(task):
    q = {"id": task["id"].split("/")[1], "secrets": bool(task.get("secrets")), "question": task["message"], "needs": task.get("needs") or
         list(dict.fromkeys(k for e in task.get("expect", []) for k in (e.get("source"), e.get("target"), e.get("node"), e.get("inside")) if k and k != "new"))}
    if "type" in task:
        return {**q, "type": task["type"], "facts": task["facts"], "cite": task["cite"], "forbidden": [], "answerable": task["answerable"]}
    return {**q, "type": "building", "expect": {"ask": task["expect_ask"]} if "expect_ask" in task else {"actions": task["expect"]}}


def target(task, ids):
    """The reply the model should give."""
    if "type" in task:
        return task["reply"].rstrip() + " " + "".join(f"[{ids[k]}]" for k in task["cite"]) if task["answerable"] else REFUSAL
    steps, found = [], []
    for s in task["steps"]:
        s = dict(s)
        for field in ("from", "to", "inside", "node"):
            if isinstance(s.get(field), str) and s[field].startswith("@"):
                s[field] = ids[s[field][1:]]
                found.append(s[field])
        if s["do"] == "ask":
            s["question"] = task["reply"]
        steps.append(s)
    found += [ids[k] for k in task.get("ask", [])]
    return compact({"found": sorted(set(found)), "reply": task["reply"], "steps": steps})


def judge(folders, lines):
    out = subprocess.run([str(BENCH), "judge", *folders, "--harness"], input="\n".join(json.dumps(l) for l in lines) + "\n",
                         capture_output=True, text=True, encoding="utf-8")
    if out.returncode:
        sys.exit(out.stderr[-2000:])
    marks = [json.loads(l) for l in out.stdout.splitlines()][1:]  # the first line says it is ready
    wrong = [m["error"] for m in marks if "error" in m]
    if wrong or len(marks) != len(lines):
        sys.exit(f"the judge refused {len(wrong)} of {len(lines)} lines: {wrong[:2]}")
    return marks


def main(held=6, aids="examples,names", only=None):
    """`only` names one set by its mark: just that one is assembled, into sft<mark>.jsonl and dev<mark>.jsonl."""
    kept, contexts = defaultdict(list), {}
    for t in [t for file in sorted(DATA.glob(f"kept{only}.jsonl" if only else "kept*.jsonl")) for t in read_jsonl(file)]:
        kept[t["world"]].append(t)
    folders = {}
    for world, tasks in kept.items():
        folder = DATA / "worlds" / world
        (folder / "questions.json").write_text(json.dumps([question(t) for t in tasks], ensure_ascii=False), encoding="utf-8")
        folders[folder.as_posix()] = world
        contexts[folder.as_posix()] = {t["id"].split("/")[1]: t["context"] for t in tasks}
    (DATA / "contexts.json").write_text(json.dumps(contexts), encoding="utf-8")
    names = list(folders)
    done = subprocess.run([str(BENCH), "requests", *names, "--out", str(DATA / "requests.jsonl"), "--contexts", str(DATA / "contexts.json"),
                           "--aids", aids], capture_output=True, text=True, encoding="utf-8")
    if done.returncode:
        sys.exit(done.stderr[-3000:])
    by_id = {t["id"]: t for tasks in kept.values() for t in tasks}
    lines = []
    for r in read_jsonl(DATA / "requests.jsonl"):
        task = by_id[f"{folders[r['world']]}/{r['id']}"]
        lines.append({"task": task["id"], "kind": task.get("type") or task["kind"], "messages": r["messages"], "schema": r["schema"], "maxTokens": r["maxTokens"],
                      "world": r["world"], "id": r["id"], "context": task["context"], "reply": target(task, r["ids"])})
    marks = judge(names, [{k: l[k] for k in ("world", "id", "reply", "context")} for l in lines])
    assert len(marks) == len(lines)
    why, good = Counter(), []
    for line, mark in zip(lines, marks):
        if mark["correct"] and not mark["invented"]:
            good.append(line)
        else:
            why[(line["kind"], str((mark["failures"] + [f"invented {i}" for i in mark["invented"]])[:1])[:90])] += 1
    for key, n in why.most_common(25):
        print(n, *key, sep=" | ")
    settings = sorted(p.name.split("-")[0] for p in (DATA / "worlds").iterdir())
    settings = sorted(set(settings))
    back = set(settings[-held:])
    random.Random(1).shuffle(good)
    second = [l for l in good if "-v" in l["task"] and l["task"].split("-")[0] not in back]
    if second and not only and not (DATA / "keptw.jsonl").exists():  # round 2: every new example, and some of the first set so that nothing is forgotten
        first = [l for l in good if "-v" not in l["task"] and l["task"].split("-")[0] not in back]
        mixed = second + first[:700]
        random.Random(2).shuffle(mixed)
        with (DATA / "sft2.jsonl").open("w", encoding="utf-8") as f:
            f.writelines(json.dumps(l, ensure_ascii=False) + "\n" for l in mixed)
        print("sft2", len(mixed), dict(Counter(l["kind"] for l in mixed)))
    if only:
        for name, part in ((f"sft{only}", [l for l in good if l["task"].split("-")[0] not in back]), (f"dev{only}", [l for l in good if l["task"].split("-")[0] in back])):
            with (DATA / f"{name}.jsonl").open("w", encoding="utf-8") as f:
                f.writelines(json.dumps(l, ensure_ascii=False) + "\n" for l in part)
            print(name, len(part), dict(Counter(l["kind"] for l in part)))
        return
    third = [l for l in good if l["world"].split("-")[-1].startswith("w")]
    if third:  # for reinforcement learning: the third set, and a few of the second
        good = [l for l in good if not l["world"].split("-")[-1].startswith("w")]
        rl = [l for l in third if l["task"].split("-")[0] not in back] + second[:250]
        random.Random(3).shuffle(rl)
        for name, part in (("rl", rl), ("devw", [l for l in third if l["task"].split("-")[0] in back])):
            with (DATA / f"{name}.jsonl").open("w", encoding="utf-8") as f:
                f.writelines(json.dumps(l, ensure_ascii=False) + "\n" for l in part)
            print(name, len(part), dict(Counter(l["kind"] for l in part)))
    for name, part in (("sft", [l for l in good if l["task"].split("-")[0] not in back]), ("dev", [l for l in good if l["task"].split("-")[0] in back])):
        with (DATA / f"{name}.jsonl").open("w", encoding="utf-8") as f:
            for l in part:
                f.write(json.dumps(l, ensure_ascii=False) + "\n")
        print(name, len(part), dict(Counter(l["kind"] for l in part)))


if __name__ == "__main__":
    main(*(int(x) if x.isdigit() else x for x in sys.argv[1:]))
