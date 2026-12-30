"""Has Qwen3.5 9B invent what training Worlds are made of: settings, entries and relationship phrases.

None of the text is written here (ADR 0038): this file only says what is wanted.
Usage: ingredients.py <number of settings>
"""
import json, sys
from ingredients_pairs import PAIRS
from llm import RESEARCH, Server, ask_all

OUT = RESEARCH / "data"
SYSTEM = {"role": "system", "content": "You invent original material for tabletop fantasy campaigns. Be varied and specific. "
          "Never use names from published settings, books, films or games. Answer in JSON."}
text = {"type": "string"}
# Longest text of each field. Without a limit the model sometimes runs on inside one string.
LONGEST = {"name": 32, "hook": 110, "trait": 45, "role": 30, "secret": 120, "keyword": 28, "phrase": 32, "ended": 36, "reverse": 36}


MEANING = {"hook": "hook: one short plain sentence of at most 14 words, in everyday language, that names no other entry.",
           "trait": "trait: a short phrase of 2 to 6 words, a habit, a look or a possession.", "role": "role: 1 to 3 words."}


def field(name):
    if name == "letters":
        return {"type": "string", "pattern": "^[A-Z]{2,3}$"}
    if name == "kind":
        return {"type": "string", "enum": ["City", "Town", "Village", "Region", "Kingdom"]}
    return {"type": "string", "pattern": "^[A-Z][A-Za-z ,.'-]{1,%d}$" % LONGEST[name] if name in ("name", "hook", "trait", "secret")
            else "^[A-Za-z' -]{2,%d}$" % LONGEST[name]}


def listing(fields, count):
    item = {"type": "object", "properties": {f: field(f) for f in fields}, "required": list(fields), "additionalProperties": False}
    return {"type": "array", "items": item, "minItems": count, "maxItems": count}


def whole(properties):
    return {"type": "object", "properties": properties, "required": list(properties), "additionalProperties": False}


# What one setting has: the group, how many, the fields asked for, and what they are.
GROUPS = [
    ("people", 26, ("name", "role", "hook", "trait"), "people of every rank, trade, age and culture; a mix of single names, full names and titled names"),
    ("settlements", 9, ("name", "kind", "hook", "trait"), "settlements; kind is City, Town or Village"),
    ("regions", 4, ("name", "kind", "hook"), "large areas; kind is Region or Kingdom"),
    ("factions", 8, ("name", "hook", "trait"), "groups such as guilds, orders, crews, cults and noble houses"),
    ("sites", 9, ("name", "hook"), "places of interest such as inns, shrines, ruins, mines, towers and caves"),
    ("objects", 6, ("name", "hook"), "named items such as weapons, relics, books and tools"),
    ("creatures", 3, ("name", "hook"), "named beasts or monsters"),
    ("events", 4, ("name", "hook"), "named past events"),
    ("vessels", 3, ("name", "hook"), "named ships, barges, wagons or other vessels"),
    ("deities", 2, ("name", "hook"), "gods or saints"),
    ("months", 6, ("name",), "month names, one word each"),
    ("eras", 2, ("name", "letters"), "ages of history; letters is a 2 or 3 letter abbreviation for years in it"),
    ("secrets", 5, ("secret", "keyword"), "secrets a person could hide, each one sentence starting with They; keyword is one unusual word or pair of words copied from the sentence"),
]

THEMES = ("work, rank, duty and membership", "origin, home, family and friendship", "debts, trade, property and gifts",
          "quarrels, crimes, hunts and secrets", "history, travel, craft and belief")



def main(count):
    with Server("qwen9b", slots=6, context=3072) as server:
        themes = ask_all(server, [
            {"id": f"themes-{n}", "temperature": 1.0, "seed": n, "max_tokens": 1500,
             "schema": whole({"settings": {"type": "array", "items": text, "minItems": 15, "maxItems": 15}}),
             "messages": [SYSTEM, {"role": "user", "content": "List 15 campaign settings such as real tabletop groups play in. "
                          "Most are down-to-earth places with farms, courts, trade and old quarrels; a few are strange. They differ in climate, "
                          f"culture, history, mood and naming language. At least ten hold no magic at all. One plain sentence each, with no proper names. Batch {n + 1}."}]}
            for n in range((count + 14) // 15 + 2)], OUT / "themes.jsonl")
        settings = []
        for value in themes.values():
            for setting in json.loads(value)["settings"]:
                if setting not in settings:
                    settings.append(setting)
        settings = settings[:count]
        print(len(settings), "settings")

        jobs = []
        for name, number, fields, what in GROUPS:
            for n, setting in enumerate(settings):
                jobs.append({"id": f"{n:03}/{name}", "temperature": 0.7, "top_p": 0.95, "min_p": 0.05, "seed": n, "max_tokens": 90 * number,
                             "schema": whole({name: listing(fields, number)}),
                             "messages": [SYSTEM, {"role": "user", "content":
                                 f"Campaign setting: {setting}\n\nInvent {number} {what}. Names sound like they belong together and are easy to read. Every name is different and shares no "
                                 "main word with another. " + " ".join(MEANING[f] for f in fields if f in MEANING)}]})
        jobs.sort(key=lambda j: j["id"])  # whole settings first, so that a stopped run is still of use
        for kind, (one, other) in PAIRS.items():
            for n, theme in enumerate(THEMES):
                jobs.append({"id": f"pairs/{kind}/{n}", "temperature": 0.7, "top_p": 0.95, "min_p": 0.05, "seed": n, "max_tokens": 700,
                             "schema": whole({"relations": listing(("phrase", "ended"), 14)}),
                             "messages": [SYSTEM, {"role": "user", "content":
                                 f"A game master keeps a book of lore with relationships in it. List 14 different relationships from {one} (A) to "
                                 f"{other} (B) about {theme}, of the kind a game master writes down. \"phrase\" goes between A and B in the present "
                                 "tense, 1 to 4 words, lower case, such that \"A phrase B\" reads as a full statement about two named entries. "
                                 "\"ended\" is the same phrase in the past tense. No two mean the same."}]})
            for n, shape in enumerate(("Each phrase has 2 to 4 words and ends in a preposition such as of, in, for, by, to or with.",
                                       "Each phrase is a common verb, alone or with a preposition.",
                                       "Each phrase starts with is and names a role, an office, a bond or a family tie, and ends in of, to, by, in or at.")):
                jobs.append({"id": f"common/{kind}/{n}", "temperature": 0.4, "seed": n, "max_tokens": 700,
                             "schema": whole({"relations": listing(("phrase", "ended"), 14)}),
                             "messages": [SYSTEM, {"role": "user", "content":
                                 f"A game master keeps a book of lore with relationships in it. List the 14 most ordinary and most often used relationships "
                                 f"from {one} (A) to {other} (B). \"phrase\" goes between A and B in the present tense, lower case, such that "
                                 f"\"A phrase B\" reads as a full statement about two named entries. {shape} \"ended\" is the same phrase in the past tense."}]})
        ask_all(server, jobs, OUT / "ingredients.jsonl")


main(int(sys.argv[1]))
