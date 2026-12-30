"""Asks Qwen3.5 9B of every relationship phrase whether it reads as a full statement between two names. compose.py leaves out the others."""
from compose import DATA, load
from ingredients_pairs import PAIRS
from llm import Server, ask_all

_, pairs = load()
SCHEMA = {"type": "object", "properties": {"fits": {"type": "boolean"}}, "required": ["fits"], "additionalProperties": False}
NAMES = {"person": ("Mara Venn", "Tobin"), "faction": ("the Reed Wardens", "the Tin Choir"), "settlement": ("Oldmere", "Hask"), "site": ("the Low Mill", "the Low Mill"),
         "object": ("the Bent Crown", "the Bent Crown"), "creature": ("Greymaw", "Greymaw"), "event": ("the Long Frost", "the Long Frost")}
jobs = []
for kind, relations in pairs.items():
    one, other = kind.split("-")
    for r in relations:
        a, b = NAMES[one][0], NAMES[other][1]
        jobs.append({"id": f"{kind}/{r['phrase']}", "max_tokens": 20, "schema": SCHEMA, "messages": [{"role": "user", "content":
            f"A lore book has relationships written as \"name, phrase, name\". This one goes from {PAIRS[kind][0]} to {PAIRS[kind][1]}:\n\n{a} {r['phrase']} {b}.\n\n"
            "fits: true only when this is a complete, grammatical sentence with no word missing, and it makes sense between two such entries in a fantasy world."}]})
with Server("qwen9b", slots=6, context=1024) as server:
    answers = ask_all(server, jobs, DATA / "phrases.jsonl")
print(sum('true' in t for t in answers.values()), "of", len(answers), "fit")
