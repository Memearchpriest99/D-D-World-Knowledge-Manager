"""Writes the control World (ADR 0033): The Verrin Reach padded to 1,500 Nodes with unrelated filler.

Run: python make_control.py (from this folder). Reads ../verrin-reach. The questions are the 300-Node World's
questions with no building tasks: check refuses building tasks on the control (bad_task in check.rs).
"""
import importlib.util
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "..", "verrin-reach")
GEN = os.path.join(HERE, "..", "quellan-basin", "filler_gen.py")
TOTAL = 1500


def main():
    spec = importlib.util.spec_from_file_location("filler_gen", GEN)
    filler = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(filler)

    with open(os.path.join(SRC, "facts.json"), encoding="utf-8") as f:
        facts = json.load(f)
    with open(os.path.join(SRC, "questions.json"), encoding="utf-8") as f:
        questions = json.load(f)

    spellings = set()
    for item in questions:
        for group in item.get("facts", []):
            spellings.update(group)
        spellings.update(item.get("forbidden", []))
    spellings.update(n["title"] for n in facts["nodes"])
    spellings.update(n["key"] for n in facts["nodes"] if len(n["key"]) > 3)

    extra = filler.filler_nodes(TOTAL - len(facts["nodes"]), seed=1500, avoid=spellings)
    facts["name"] = "The Verrin Reach (control)"
    facts["sizeClass"] = 1500
    facts["control"] = True
    facts["nodes"] = facts["nodes"] + extra["nodes"]
    facts["edges"] = facts["edges"] + extra["edges"]

    kept = [item for item in questions if not item.get("type", "").startswith("building")]
    with open(os.path.join(HERE, "facts.json"), "w", encoding="utf-8") as f:
        json.dump(facts, f, ensure_ascii=False, indent=2)
        f.write("\n")
    with open(os.path.join(HERE, "questions.json"), "w", encoding="utf-8") as f:
        json.dump(kept, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print("nodes", len(facts["nodes"]), "edges", len(facts["edges"]), "questions", len(kept))


if __name__ == "__main__":
    main()
