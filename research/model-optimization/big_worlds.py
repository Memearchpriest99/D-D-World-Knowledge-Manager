"""Joins the generated Worlds of the described tasks into a few large ones, so that search has as much to look through as in a
real World. Tasks whose entry is described and not named are kept; those that need an entry left out are not.
Usage: big_worlds.py [Worlds to make]. Writes <data>/big/big<n>, for `official.sh` with WORLDS=<data>/big."""
import json, sys
from collections import Counter, defaultdict
from llm import RESEARCH, read_jsonl

DATA = RESEARCH / "data"

count = int(sys.argv[1]) if len(sys.argv) > 1 else 3
kinds = {(t["world"], t["id"].split("/")[1]): t["kind"] for t in read_jsonl(DATA / "keptm.jsonl")}
names = sorted({w for w, _ in kinds if w.endswith("m0")})
for at in range(count):
    nodes, edges, asked, titles, first = [], [], [], set(), None
    for w in names[at::count]:
        facts = json.loads((DATA / "worlds" / w / "facts.json").read_text(encoding="utf-8"))
        first = first or facts
        mark, kept = w.split("-")[0], {}
        for n in facts["nodes"]:
            if n["title"].lower() not in titles:
                kept[n["key"]] = f"{mark}{n['key']}"
                titles.add(n["title"].lower())
                nodes.append({k: v for k, v in n.items() if k not in ("start", "end", "pinned")} | {"key": kept[n["key"]]})
        lost = {e[s] for e in facts["edges"] for s in ("source", "target")} - set(kept)
        for e in facts["edges"]:
            if e["source"] in kept and e["target"] in kept and e.get("time") != "future" and not set(e.get("audiences", [])) & lost:
                e = {k: v for k, v in e.items() if k not in ("since", "until")} | {"source": kept[e["source"]], "target": kept[e["target"]]}
                if "audiences" in e:
                    e["audiences"] = [kept[a] for a in e["audiences"]]
                edges.append(e)
        for q in json.loads((DATA / "worlds" / w / "questions.json").read_text(encoding="utf-8")):
            if kinds.get((w, q["id"])) != "described" or set(q["needs"]) & lost or "actions" not in q["expect"]:
                continue
            actions = [{k: kept.get(v, v) if k in ("source", "target", "node", "inside") else v for k, v in a.items()} for a in q["expect"]["actions"]]
            asked.append(q | {"id": f"{mark}{q['id']}", "needs": [kept[n] for n in q["needs"]], "expect": {**q["expect"], "actions": actions}})
    calendar = first["calendar"] | {"present": first["calendar"]["present"] | {"year": 2000}}
    folder = DATA / "big" / f"big{at}"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "facts.json").write_text(json.dumps({"name": f"Big {at}", "nodes": nodes, "edges": edges, "calendar": calendar, "eras": []}, ensure_ascii=False), encoding="utf-8")
    (folder / "questions.json").write_text(json.dumps(asked, ensure_ascii=False), encoding="utf-8")
    print(folder.name, len(nodes), "entries,", len(edges), "relationships,", len(asked), "tasks")
