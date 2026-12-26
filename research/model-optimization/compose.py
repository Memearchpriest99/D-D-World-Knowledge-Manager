"""Joins the ingredients into small Worlds and draws tasks with known answers. Makes structure only: every name, sentence
and relationship phrase comes from the ingredients (ADR 0038).

Usage: compose.py <Worlds per setting> <seed>
Writes data/worlds/<id>/facts.json and data/tasks.jsonl. The wording of each task is added by word.py.
"""
import json, random, re, shutil, sys
from collections import defaultdict
from ask_lore import Questions
from llm import RESEARCH, read_jsonl

DATA = RESEARCH / "data"
LABEL = {"people": "Person", "factions": "Faction", "sites": "Dungeon/POI", "objects": "Artifact/Object",
         "creatures": "Creature", "events": "Event", "vessels": "Vessel", "deities": "Deity"}
KIND = {"people": "person", "factions": "faction", "settlements": "settlement", "sites": "site", "objects": "object",
        "creatures": "creature", "events": "event", "vessels": "object"}
TAKE = {"people": (14, 26), "settlements": (4, 9), "regions": (2, 4), "factions": (4, 8), "sites": (4, 9), "objects": (3, 6),
        "creatures": (1, 3), "events": (2, 4), "vessels": (1, 3), "deities": (0, 2)}


def clean(text):
    return re.sub(r"\s+", " ", text).strip().strip('"').rstrip(".").strip()


def bare(title):
    return re.sub(r"^the ", "", title.lower())


def phrase(text):
    return re.sub(r"( (the|a|an|b))+$", "", clean(text).lower())


# A phrase that can stand between two names is one verb, or ends in one of these ("lives in", "is the captain of").
JOINS = set("of to by for with in at from on against into as over under near through behind after about upon within across beneath beside around "
            "toward towards between outside inside before during".split())


def joins(text):
    words = text.split()
    return "b" not in words and (len(words) == 1 or words[-1] in JOINS or (len(words) == 2 and words[0] in ("secretly", "once", "openly", "often", "still", "co")))


def load():
    settings, pairs = defaultdict(dict), defaultdict(list)
    refused = {r["id"] for r in read_jsonl(DATA / "phrases.jsonl") if not json.loads(r["text"])["fits"]}
    for row in sorted(read_jsonl(DATA / "ingredients.jsonl"), key=lambda r: r["id"]):  # "common" comes before "pairs"
        try:
            value = json.loads(row["text"])
        except json.JSONDecodeError:
            continue
        head, rest = row["id"].split("/", 1)
        if head in ("pairs", "common"):
            kind = rest.split("/")[0]
            for r in value["relations"]:
                r = {k: phrase(v) for k, v in r.items()}
                ok = joins(r["phrase"]) and joins(r["ended"]) and all(re.fullmatch(r"[a-z' -]{3,32}", r[k]) and len(r[k].split()) <= 5 for k in ("phrase", "ended"))
                if ok and f"{kind}/{r['phrase']}" not in refused and r["phrase"] != r["ended"] and r["phrase"] not in [q["phrase"] for q in pairs[kind]]:
                    pairs[kind].append({**r, "common": head == "common"})
        else:
            settings[head][rest] = value[rest]
    return settings, pairs


def draw(rng, relations):
    """Mostly the ordinary relationships, as in real lore."""
    common = [r for r in relations if r["common"]]
    return rng.choice(common if common and rng.random() < 0.7 else relations)


class World:
    v3 = False  # the set for reinforcement learning adds entries with many relationships, and more that only some know
    v2 = False  # the second round adds places passed on, shared members and kinds left unsaid

    def __init__(self, id_, parts, pairs, rng):
        self.id, self.rng, self.pairs = id_, rng, pairs
        self.nodes, self.edges, self.by, self.linked = [], [], defaultdict(list), set()
        self.year = rng.randint(180, 1900)
        months = list(dict.fromkeys(re.sub(r"[^A-Za-z]", "", m["name"]) for m in parts.get("months", [])))
        eras = parts.get("eras", [])
        letters = re.sub(r"[^A-Z]", "", eras[0]["letters"].upper())[:3] if eras else ""
        self.calendar = None
        if len(months) >= 4 and len(letters) >= 2:
            self.calendar = {"months": [{"name": m, "days": 30, "outsideWeek": False} for m in months], "weekdays": [],
                             "daysPerWeek": 6, "present": {"year": self.year, "month": 1, "day": 5}}
            # The last age holds all recorded years; an older one comes before it.
            self.eras = [{"name": clean(eras[-1]["name"]) + " (before)", "primary": "after", "hook": "", "secret": False},
                         {"name": clean(eras[0]["name"]), "start": {"year": 1}, "primary": "after", "hook": "", "secret": False,
                          "epoch": {"beforeLabel": "B" + letters, "afterLabel": letters, "yearZero": False}}]
        words, spare = set(), defaultdict(list)
        for group, (low, high) in TAKE.items():
            entries = [e for e in parts.get(group, []) if 2 < len(clean(e["name"])) <= 40 and not re.search(r"[\[\]\"\d:;,]", e["name"])]
            rng.shuffle(entries)
            want = rng.randint(low, high)
            for e in entries:
                title = clean(e["name"])
                if bare(title) in words:
                    continue
                words.add(bare(title))
                if len(self.by[group]) < want:
                    self.add(group, title, e)
                else:
                    spare[group].append((title, e))
        self.spare = spare
        for person, s in zip(rng.sample(self.by["people"], min(len(self.by["people"]), 4)), parts.get("secrets", [])):
            text, key = clean(s["secret"]) + ".", clean(s["keyword"])
            if key and key.lower() in text.lower() and rng.random() < 0.7:
                person["secrets"], person["telltales"] = text, [key]
        self.link()

    def add(self, group, title, e):
        label = LABEL.get(group) or (e.get("kind", "").strip().title() if e.get("kind", "").strip().title() in
                                     ("City", "Town", "Village", "Region", "Kingdom") else {"settlements": "Town"}.get(group, "Region"))
        hook = clean(e.get("hook", ""))
        node = {"key": f"n{len(self.nodes)}", "title": title, "labels": [label], "hook": hook + "." if hook else ""}
        if e.get("trait") and self.rng.random() < 0.6:
            node["traits"] = [clean(e["trait"])]
        if group == "events" and self.calendar:
            node["start"] = {"year": self.rng.randint(1, self.year)}
        self.nodes.append(node)
        self.by[group].append(node)
        node["_group"] = group
        return node

    def edge(self, a, b, predicate, relation=None, **more):
        pair = frozenset((a["key"], b["key"]))
        if a is b or pair in self.linked:
            return None
        self.linked.add(pair)
        e = {"source": a["key"], "target": b["key"], "predicate": predicate, **more}
        self.edges.append((e, relation))
        return e

    def link(self):
        rng, by = self.rng, self.by
        for s in by["settlements"]:
            if by["regions"]:
                self.edge(s, rng.choice(by["regions"]), "located in", containment=True)
        for s in by["sites"] + by["creatures"] + by["objects"]:
            if rng.random() < 0.8:
                self.edge(s, rng.choice(by["settlements"] + by["regions"] + (by["sites"] if s["_group"] != "sites" else [])), "located in", containment=True)
        for p in by["people"] + by["factions"]:
            if rng.random() < 0.55:
                self.edge(p, rng.choice(by["settlements"]), "located in", containment=True)
        # Groups with several members under one phrase, for lists and mixed membership.
        for f in by["factions"]:
            relation = draw(rng, self.pairs["person-faction"])
            for p in rng.sample(by["people"], min(len(by["people"]), rng.randint(2, 5))):
                self.related(p, f, relation)
        self.passed = []
        if self.v2:
            self.more_groups()
        if self.v3:
            for hub in rng.sample(by["factions"], 2) + rng.sample(by["settlements"], 2) + rng.sample(by["people"], 2):
                others = [n for n in self.nodes if n is not hub and KIND.get(n["_group"])]
                for other in rng.sample(others, min(len(others), rng.randint(8, 18))):
                    for a, b in ((other, hub), (hub, other)):
                        kind = f"{KIND[a['_group']]}-{KIND[b['_group']]}"
                        if kind in self.pairs:
                            self.related(a, b, draw(rng, self.pairs[kind]))
                            break
        for _ in range(len(self.nodes)):
            kind = rng.choice(list(self.pairs))
            one, other = kind.split("-")
            a = rng.choice([n for n in self.nodes if KIND.get(n["_group"]) == one] or [None])
            b = rng.choice([n for n in self.nodes if KIND.get(n["_group"]) == other] or [None])
            if a and b:
                self.related(a, b, draw(rng, self.pairs[kind]))

    def more_groups(self):
        """Places held by one person after another, and groups that share members."""
        rng, by = self.rng, self.by
        if self.calendar:
            for target in rng.sample(by["factions"] + by["settlements"], min(3, len(by["factions"]))):
                kind = "person-" + KIND[target["_group"]]
                relation = draw(rng, self.pairs[kind])
                people = [p for p in by["people"] if frozenset((p["key"], target["key"])) not in self.linked]
                if len(people) < 3 or any(e["target"] == target["key"] and r is relation for e, r in self.edges):
                    continue
                year, holders = max(1, self.year - rng.randint(40, 120)), []
                chosen = rng.sample(people, rng.choice([2, 3]))
                for n, p in enumerate(chosen):
                    until = None if n == len(chosen) - 1 else min(self.year - 2, year + rng.randint(5, 35))
                    self.edge(p, target, relation["phrase"] if until is None else relation["ended"], relation, since={"year": year},
                              **({"time": "past", "until": {"year": until}} if until else {}))
                    holders.append((p["key"], year, until))
                    year = until or year
                self.passed.append((target["key"], relation, holders))
        targets = by["factions"] + by["settlements"]
        for _ in range(3):
            one, two = rng.sample(targets, 2)
            free = [p for p in by["people"] if not {frozenset((p["key"], t["key"])) for t in (one, two)} & self.linked]
            if len(free) < 4:
                continue
            some = rng.sample(free, min(len(free), rng.randint(3, 5)))
            r1, r2 = (draw(rng, self.pairs["person-" + KIND[t["_group"]]]) for t in (one, two))
            for n, p in enumerate(some):
                self.edge(p, one, r1["phrase"], r1)
                if n < rng.randint(1, 2):
                    self.edge(p, two, r2["phrase"], r2)

    def related(self, a, b, relation):
        rng = self.rng
        past, more = rng.random() < 0.17, {}
        if past:
            more["time"] = "past"
        if not past and rng.random() < 0.09:
            more["certainty"] = "rumor"
        if self.calendar and rng.random() < 0.35:
            since = rng.randint(max(1, self.year - 90), self.year - 1)
            more["since"] = {"year": since}
            if past and rng.random() < 0.8:
                more["until"] = {"year": rng.randint(since + 1, self.year)} if since + 1 <= self.year else {"year": self.year}
        if rng.random() < (0.12 if self.v3 else 0.05):
            more["audiences"] = [p["key"] for p in rng.sample(self.by["people"], 2)]
        return self.edge(a, b, relation["ended"] if past else relation["phrase"], relation, **more)

    def facts(self):
        nodes = [{k: v for k, v in n.items() if not k.startswith("_")} for n in self.nodes]
        out = {"name": f"World {self.id}", "nodes": nodes, "edges": [e for e, _ in self.edges]}
        if self.calendar:
            out["calendar"], out["eras"] = self.calendar, self.eras
        return out


# Steps are written in the order of the schema that constrains them: alphabetical, `do` first.


def step(do, **fields):
    return {"do": do, **{k: fields[k] for k in sorted(fields)}}


def add_step(a, predicate, b, unconfirmed=False, since=None):
    return step("addEdge", **{"from": a, "predicate": predicate, "to": b, "trueNow": True, "unconfirmed": unconfirmed,
                              "validFrom": since, "validTo": None})


NOUN = {"people": "person", "factions": "group", "settlements": "town", "regions": "region", "sites": "place", "objects": "object", "vessels": "ship",
        "events": "event", "creatures": "creature"}


class Tasks:
    """Draws tasks from a World. An end of a step is a Node's key as `@key`, turned into its number when the prompt is made,
    or a new entry's title. `say` is what the DM means, for the model that words it; `others` are changes it must not be
    mistaken for, for the read-back."""

    def __init__(self, world):
        self.w, self.rng, self.t = world, world.rng, {n["key"]: n for n in world.nodes}
        self.current = [(e, r) for e, r in world.edges if e.get("time") != "past" and r]

    def title(self, key):
        return self.t[key]["title"]

    def line(self, e):
        return f"{self.title(e['source'])} {e['predicate']} {self.title(e['target'])}"

    def pair(self, new=None):
        """Two entries with no relationship between them yet, and a phrase that fits. `new` is the group of a new first one."""
        for _ in range(60):
            kind = self.rng.choice(["person-faction", "person-person", "person-object", "person-site", "person-settlement"] * 2 + list(self.w.pairs))
            one, other = kind.split("-")
            relation = draw(self.rng, self.w.pairs[kind])
            ends = [n for n in self.w.nodes if KIND.get(n["_group"]) == other]
            starts = [n for n in self.w.nodes if KIND.get(n["_group"]) == one]
            if new:
                if one != new or not ends:
                    continue
                return None, self.rng.choice(ends), relation
            if not starts or not ends:
                continue
            a, b = self.rng.choice(starts), self.rng.choice(ends)
            if a is not b and frozenset((a["key"], b["key"])) not in self.w.linked:
                return a, b, relation
        return None

    def newcomer(self, groups=("people", "people", "people", "factions", "sites", "settlements", "objects", "vessels")):
        for _ in range(20):
            group = self.rng.choice(groups)
            if self.w.spare[group]:
                title, e = self.w.spare[group].pop()
                label = LABEL.get(group) or e.get("kind", "Town").strip().title()
                return group, title, clean(e.get("hook", "")) + ".", label if label in ("City", "Town", "Village") or group in LABEL else "Town"
        return None

    def place(self):
        return self.rng.choice(self.w.by["settlements"] + self.w.by["regions"] + self.w.by["sites"][:2])

    def make(self, kind):
        return getattr(self, kind)()

    def add_edge(self):
        found = self.pair()
        if not found:
            return None
        a, b, r = found
        rumor = self.rng.random() < 0.12
        since = str(self.rng.randint(max(1, self.w.year - 60), self.w.year)) if self.w.calendar and self.rng.random() < 0.12 else None
        fact = f"{a['title']} {r['phrase']} {b['title']}"
        extra = (" This is only a rumour, not confirmed." if rumor else "") + (f" It has been so since the year {since}." if since else "")
        return {"say": f"A new relationship to record: \"{fact}\".{extra}", "names": [a["title"], b["title"]],
                "expect": [{"do": "addEdge", "source": a["key"], "target": b["key"]}],
                "steps": [add_step("@" + a["key"], r["phrase"], "@" + b["key"], rumor, since)],
                "truth": f"Add a relationship: {fact}.",
                "others": [f"Add a relationship: {b['title']} {r['phrase']} {a['title']}.", f"End the relationship: {fact}.",
                           f"Create a new entry called {a['title']}."]}

    def move_in(self):
        a = self.rng.choice(self.w.by["people"] + self.w.by["factions"] + self.w.by["objects"])
        b = self.place()
        if a is b or frozenset((a["key"], b["key"])) in self.w.linked:
            return None
        return {"say": f"{a['title']}, which exists already, is located in {b['title']}. Record where it is.", "names": [a["title"], b["title"]],
                "expect": [{"do": "addEdge", "source": a["key"], "target": b["key"]}],
                "steps": [add_step("@" + a["key"], "located in", "@" + b["key"])],
                "truth": f"Record that {a['title']} is located in {b['title']}.",
                "others": [f"Record that {b['title']} is located in {a['title']}.", f"Create a new entry called {a['title']}.",
                           f"End the relationship: {a['title']} located in {b['title']}."]}

    def two_edges(self):
        one, two = self.pair(), self.pair()
        if not one or not two or {n["key"] for n in one[:2]} & {n["key"] for n in two[:2]}:
            return None
        a, b, r = one
        # The second change is about the same first entry, as in "she has joined X and now owes Y".
        ends = [n for n in self.w.by["people"] if n is not a and n is not b and frozenset((a["key"], n["key"])) not in self.w.linked]
        if a["_group"] != "people" or not ends:
            return None
        c, q = self.rng.choice(ends), draw(self.rng, self.w.pairs["person-person"])
        f1, f2 = f"{a['title']} {r['phrase']} {b['title']}", f"{a['title']} {q['phrase']} {c['title']}"
        return {"say": f"Two new relationships to record: \"{f1}\" and \"{f2}\".", "names": [a["title"], b["title"], c["title"]],
                "expect": [{"do": "addEdge", "source": a["key"], "target": b["key"]}, {"do": "addEdge", "source": a["key"], "target": c["key"]}],
                "steps": [add_step("@" + a["key"], r["phrase"], "@" + b["key"]), add_step("@" + a["key"], q["phrase"], "@" + c["key"])],
                "truth": f"Add two relationships: {f1}; {f2}.",
                "others": [f"Add one relationship only: {f1}.", f"End two relationships: {f1}; {f2}.", f"Add two relationships: {f1}; {c['title']} {b['title']}."]}

    def kind_of(self, label):
        """The DM often does not name the Label: an inn is a Dungeon/POI, a smith is a Person."""
        if self.w.v2 and self.rng.random() < (0.8 if self.w.v3 else 0.55):
            return f". (It belongs under {label}, but the message does not use that word and says in passing, in one or two other words, what sort of thing or person it is)"
        return f", of the kind {label}"

    def create(self):
        new = self.newcomer()
        if not new:
            return None
        group, title, hook, label = new
        inside = self.place() if self.rng.random() < 0.7 else None
        where = f", located in {inside['title']}" if inside else ""
        expect = {"do": "createNode", "labels": [label]}
        if inside:
            expect["inside"] = inside["key"]
        return {"say": f"A new entry is to be made: {title}{self.kind_of(label)}{where}. What it is: {hook}", "names": [title] + ([inside["title"]] if inside else []),
                "expect": [expect], "new": [title],
                "steps": [step("createNode", title=title, labels=[label], hook=hook, inside="@" + inside["key"] if inside else None)],
                "truth": f"Create a new {label} called {title}{where}.",
                "others": [f"Change the description of {title}, which exists already.", f"Create a new {label} called {inside['title'] if inside else self.place()['title']}.",
                           f"Create a new {label} called {title} and add a relationship to another person."]}

    def create_linked(self):
        for _ in range(8):
            new = self.newcomer(("people", "people", "people", "factions", "vessels", "objects"))
            if not new:
                return None
            group, title, hook, label = new
            forward = self.rng.random() < 0.72
            if forward:
                found = self.pair(new=KIND[group])
                if found:
                    _, other, r = found
                    break
            else:
                kinds = [k for k in self.w.pairs if k.split("-")[1] == KIND[group]]
                if not kinds:
                    continue
                kind = self.rng.choice(kinds)
                starts = [n for n in self.w.nodes if KIND.get(n["_group"]) == kind.split("-")[0]]
                if starts:
                    other, r = self.rng.choice(starts), draw(self.rng, self.w.pairs[kind])
                    break
        else:
            return None
        inside = self.place() if self.rng.random() < 0.35 else None
        if inside is other:
            inside = None
        where = f", located in {inside['title']}" if inside else ""
        expect = {"do": "createNode", "key": "new", "labels": [label]}
        if inside:
            expect["inside"] = inside["key"]
        ends = ("new", other["key"]) if forward else (other["key"], "new")
        fact = f"{title} {r['phrase']} {other['title']}" if forward else f"{other['title']} {r['phrase']} {title}"
        edge = add_step(title, r["phrase"], "@" + other["key"]) if forward else add_step("@" + other["key"], r["phrase"], title)
        return {"say": f"A new entry is to be made: {title}{self.kind_of(label)}{where}. What it is: {hook} It also has a relationship: \"{fact}\".",
                "names": [title, other["title"]] + ([inside["title"]] if inside else []), "new": [title],
                "expect": [expect, {"do": "addEdge", "source": ends[0], "target": ends[1]}],
                "steps": [step("createNode", title=title, labels=[label], hook=hook, inside="@" + inside["key"] if inside else None), edge],
                "truth": f"Create a new {label} called {title}{where}, and add the relationship: {fact}.",
                "others": [f"Create a new {label} called {title}, with no relationship to {other['title']}.",
                           f"Add a relationship between two entries that exist already: {fact}.", f"Create two new entries: {title} and {other['title']}."]}

    def edit_node(self):
        n = self.rng.choice([n for n in self.w.nodes if n["_group"] not in ("events",)])
        field = self.rng.choice(["title", "hook", "hook", "traits", "traits", "labels"])
        donor = self.rng.choice(self.w.spare[n["_group"]] or [None])
        if not donor:
            return None
        if field == "title":
            same = [t for t, _ in self.w.spare[n["_group"]]]
            if not same:
                return None
            value = self.rng.choice(same)
            what, truth = f"The entry {n['title']} is to be renamed to {value}.", f"Rename {n['title']} to {value}."
        elif field == "hook":
            value = clean(donor[1].get("hook", "")) + "."
            what, truth = f"The short description of {n['title']} is to read exactly: '{value}'", f"Change the description of {n['title']}."
        elif field == "traits":
            value = clean(donor[1].get("trait", ""))
            if not value:
                return None
            what, truth = f"The entry {n['title']} gets the trait '{value}'.", f"Add a trait to {n['title']}."
        else:
            value = self.rng.choice([l for l in ("Person", "Faction", "Dungeon/POI", "Town", "Village", "City", "Creature", "Vessel", "Artifact/Object") if l not in n["labels"]])
            what, truth = f"The entry {n['title']} is to have the label {value} instead of {n['labels'][0]}.", f"Change the label of {n['title']} to {value}."
        return {"say": what, "names": [n["title"]] + ([value] if field in ("title",) else []), "quotes": [value] if field in ("hook", "traits", "labels") else [],
                "expect": [{"do": "editNode", "node": n["key"]}], "steps": [step("editNode", node="@" + n["key"], field=field, value=value)],
                "truth": truth, "others": [f"Create a new entry like {n['title']}.", f"Add a relationship from {n['title']} to another entry.", f"Delete {n['title']}."]}

    def edit_edge(self):
        e, r = self.rng.choice(self.current)
        a, b, line = e["source"], e["target"], self.line(e)
        group = [k for k, v in self.w.pairs.items() if r in v]
        predicate, rumor, since = e["predicate"], e.get("certainty") == "rumor", str(e["since"]["year"]) if "since" in e else None
        if rumor:
            what, truth, rumor = "It was recorded as a rumour, and it has turned out to be true.", f"Mark the relationship as confirmed: {line}.", False
        else:
            choice = self.rng.choice(["rumor", "phrase", "phrase", "date"] if self.w.calendar else ["rumor", "phrase"])
            if choice == "rumor":
                what, truth, rumor = "It was recorded as certain, but it is only a rumour.", f"Mark the relationship as only a rumour: {line}.", True
            elif choice == "date":
                since = str(self.rng.randint(max(1, self.w.year - 90), self.w.year))
                what, truth = f"Its starting date is wrong or missing: it has been so since the year {since}.", f"Change the starting date of the relationship: {line}."
            else:
                predicate = self.rng.choice([q["phrase"] for q in self.w.pairs[group[0]] if q["phrase"] != predicate])
                what = f"That was never right. The relationship should instead read \"{self.title(a)} {predicate} {self.title(b)}\"."
                truth = f"Correct the relationship {line}, so that it reads: {self.title(a)} {predicate} {self.title(b)}."
        return {"say": f"Recorded now: \"{line}\". {what} The recorded relationship is to be corrected.", "names": [self.title(a), self.title(b)],
                "expect": [{"do": "editEdge", "source": a, "target": b}],
                "steps": [step("editEdge", **{"from": "@" + a, "predicate": predicate, "to": "@" + b, "trueNow": True, "unconfirmed": rumor,
                                              "validFrom": since, "validTo": None})],
                "truth": truth, "others": [f"The relationship held until now and has ended: {line}.", f"The relationship is the wrong way round: {line}.",
                                           f"Add a second relationship between {self.title(a)} and {self.title(b)}, and keep the first."]}

    def end_edge(self):
        e, _ = self.rng.choice(self.current)
        a, b, line = e["source"], e["target"], self.line(e)
        when = str(self.rng.randint(max(1, self.w.year - 5), self.w.year)) if self.w.calendar and self.rng.random() < 0.2 else None
        return {"say": f"Recorded now: \"{line}\". This was true but has ended{f' in the year {when}' if when else ''}.", "names": [self.title(a), self.title(b)],
                "expect": [{"do": "endEdge", "source": a, "target": b}],
                "steps": [step("endEdge", **{"from": "@" + a, "predicate": e["predicate"], "to": "@" + b, "validTo": when})],
                "truth": f"The relationship held until now and has ended: {line}.",
                "others": [f"Add a new relationship: {line}.", f"The relationship is the wrong way round: {line}.", f"The relationship was only a rumour: {line}."]}

    def replace_edge(self):
        e, r = self.rng.choice(self.current)
        a, b = self.t[e["source"]], self.t[e["target"]]
        others = [n for n in self.w.by[b["_group"]] if n is not a and n is not b and frozenset((a["key"], n["key"])) not in self.w.linked]
        if not others:
            return None
        c = self.rng.choice(others)
        line, new = self.line(e), f"{a['title']} {e['predicate']} {c['title']}"
        return {"say": f"Recorded now: \"{line}\". That has ended, and in its place there is now: \"{new}\".", "names": [a["title"], b["title"], c["title"]],
                "expect": [{"do": "endEdge", "source": a["key"], "target": b["key"]}, {"do": "addEdge", "source": a["key"], "target": c["key"]}],
                "steps": [step("endEdge", **{"from": "@" + a["key"], "predicate": e["predicate"], "to": "@" + b["key"], "validTo": None}),
                          add_step("@" + a["key"], e["predicate"], "@" + c["key"])],
                "truth": f"End the relationship {line}, and add: {new}.",
                "others": [f"Only add a relationship: {new}.", f"Only end the relationship: {line}.", f"End the relationship {new}, and add: {line}."]}

    def reverse_edge(self):
        e, r = self.rng.choice(self.current)
        if {self.t[e["source"]]["_group"], self.t[e["target"]]["_group"]} - {"people", "factions"}:
            return None
        a, b, line = e["source"], e["target"], self.line(e)
        right = f"{self.title(b)} {e['predicate']} {self.title(a)}"
        return {"say": f"Recorded now: \"{line}\". It was recorded the wrong way round. The truth is: \"{right}\".", "names": [self.title(a), self.title(b)],
                "expect": [{"do": "reverseEdge", "source": a, "target": b}],
                "steps": [step("reverseEdge", **{"from": "@" + a, "predicate": e["predicate"], "to": "@" + b})],
                "truth": f"The relationship is recorded the wrong way round and should read: {right}.",
                "others": [f"The relationship held until now and has ended: {line}.", f"Add a second relationship and keep the first: {right}.", f"The relationship is recorded the right way round: {line}."]}

    def ask(self):
        kind = self.rng.choice(["who", "who", "target", "target", "place", "end"])
        n = self.rng.choice([2, 2, 2, 3])
        if kind == "place":
            new = self.newcomer()
            places = self.rng.sample(self.w.by["settlements"], min(n, len(self.w.by["settlements"])))
            if not new or len(places) < 2:
                return None
            options, what = places, f"A new entry is to be made: {new[1]}, of the kind {new[3]}, located in one of these places"
            names, subject = [new[1]], f"where {new[1]} is located"
        elif kind == "end":
            by_target = defaultdict(list)
            for e, _ in self.current:
                by_target[(e["target"], e["predicate"])].append(e)
            groups = [(k, v) for k, v in by_target.items() if len(v) >= 2]
            if not groups:
                return None
            (target, predicate), edges = self.rng.choice(groups)
            options = [self.t[e["source"]] for e in self.rng.sample(edges, min(n, len(edges)))]
            what, names = f"Recorded now, for each of these: \"... {predicate} {self.title(target)}\". For one of them this has ended", [self.title(target)]
            subject = f"for whom \"{predicate} {self.title(target)}\" has ended"
        else:
            found = self.pair()
            if not found:
                return None
            a, b, r = found
            fixed, open_ = (b, a) if kind == "who" else (a, b)
            pool = [m for m in self.w.by[open_["_group"]] if m is not fixed and m is not open_]
            if len(pool) < n - 1:
                return None
            options = [open_] + self.rng.sample(pool, n - 1)
            self.rng.shuffle(options)
            fact = f"... {r['phrase']} {b['title']}" if kind == "who" else f"{a['title']} {r['phrase']} ..."
            what, names, subject = f"A new relationship to record, where the dots are one of these: \"{fact}\"", [fixed["title"]], f"who or what belongs in \"{fact}\""
        titles = [o["title"] for o in options]
        return {"say": f"{what}: {' or '.join(titles)}. The DM has not decided which, and says so.", "names": names + titles,
                "ask": [o["key"] for o in options], "expect_ask": [[t] for t in titles],
                "steps": [step("ask", question=None, suggestions=titles, top=None)], "subject": subject,
                "truth": f"It is still open which one it is: {' or '.join(titles)}.",
                "others": [f"It is settled: it is {titles[0]}.", f"It is settled: it is {titles[1]}.", f"All of them are meant: {' and '.join(titles)}."]}


    def described(self, missing):
        """A change in which one entry is not named but described by another relationship it has. When `missing`, search did not
        bring that entry: the right reply asks which one is meant, with entries of its kind that are shown as the options."""
        kind = self.rng.choice(["add_edge", "add_edge", "end_edge", "end_edge", "edit_edge", "replace_edge", "reverse_edge", "edit_node", "create_linked", "create_linked"])
        task = self.make(kind)
        if not task:
            return None
        known = [n for n in self.w.nodes if n["title"] in task["names"]]
        self.rng.shuffle(known)
        for x in known:
            about = [e for e, _ in self.current if x["key"] in (e["source"], e["target"]) and not e.get("audiences") and not e.get("certainty")]
            self.rng.shuffle(about)
            about.sort(key=lambda e: (e["source"] != x["key"], not e["predicate"].startswith("is ")))  # "the keeper of X" reads best
            for e in about:
                y = self.t[e["target"] if e["source"] == x["key"] else e["source"]]
                end = "target" if e["source"] == x["key"] else "source"
                if sum(o["predicate"] == e["predicate"] and o[end] == y["key"] for o, _ in self.w.edges) != 1 or y["title"] in task["names"]:
                    continue
                noun = NOUN.get(x["_group"], "one")
                if end == "source":
                    clue = f"the {noun} that {y['title']} {e['predicate']}"
                elif e["predicate"].startswith("is "):
                    clue = "the " + re.sub(r"^is (the |an? )?", "", e["predicate"]) + " " + y["title"]
                else:
                    clue = f"the {noun} that {e['predicate']} {y['title']}"
                names = [n for n in task["names"] if n != x["title"]] + [y["title"]]
                hide = lambda text: text.replace(x["title"], clue)
                task.update(names=names, hidden=x["title"], clue=clue, say=hide(task["say"]), truth=hide(task["truth"]),
                            others=[hide(o) for o in task["others"]], needs=[n["key"] for n in known] + [y["key"]])
                if not missing:
                    return {**task, "kind": "described"}
                near = {k for o, _ in self.w.edges for k in (o["source"], o["target"]) if x["key"] in (o["source"], o["target"])}
                shown = [n for n in self.w.nodes if n["key"] not in near and n is not x]
                self.rng.shuffle(shown)
                same = [n for n in shown if n["_group"] == x["_group"]][:self.rng.choice([2, 3, 3])]
                if len(same) < 2:
                    continue
                keys = [n["key"] for n in same] + [n["key"] for n in shown if n not in same][:self.rng.randint(4, 14)]
                self.rng.shuffle(keys)
                titles = [n["title"] for n in same]
                task.pop("expect")
                return {**task, "kind": "described_missing", "context": keys, "expect_ask": [[t] for t in titles], "ask": [],
                        "steps": [step("ask", question=None, suggestions=titles, top=None)],
                        "subject": f"who or what {clue} is, because the assistant does not find that in the lore it was given"}
        return None


MIX = {"add_edge": 20, "move_in": 4, "two_edges": 5, "create": 13, "create_linked": 18, "edit_node": 10, "edit_edge": 12, "end_edge": 10,
       "replace_edge": 6, "reverse_edge": 7, "ask": 11}


def context(world, task, rng):
    """The entries the prompt holds. Sometimes the few of Facts supplied, more often the many that search brings in: the needed
    ones, then their neighbours, then others."""
    needed = [n["key"] for n in world.nodes if n["title"] in task["names"]]
    near = [k for e, _ in world.edges for k in (e["source"], e["target"]) if {e["source"], e["target"]} & set(needed) and k not in needed]
    if world.v3:  # as search does: whole entries, the needed ones first, until about 2,500 tokens are used
        near, rest, room, keys = list(dict.fromkeys(near)), [n["key"] for n in world.nodes], rng.randint(4500, 8000), []
        rng.shuffle(near), rng.shuffle(rest), rng.shuffle(needed)
        for key in dict.fromkeys(needed + near + rest):
            size = 90 + 62 * sum(key in (e["source"], e["target"]) for e, _ in world.edges)
            if key not in needed and size > room:
                break
            room -= size
            keys.append(key)
        return keys
    near, rest = list(dict.fromkeys(near)), [n["key"] for n in world.nodes]
    rng.shuffle(near), rng.shuffle(rest)
    if rng.random() < 0.35:
        keys = list(dict.fromkeys(needed + rest))[:max(6, len(needed))]
        rng.shuffle(keys)
        return keys
    size = rng.randint(7, 26)
    rng.shuffle(needed)
    return list(dict.fromkeys(needed + near[:size // 2] + rest))[:size]


def lore(world, keys, secrets):
    """The entries as plain lines, for the read-back."""
    title, held = {n["key"]: n["title"] for n in world.nodes}, set(keys)
    lines = [f"{n['title']}: {n['hook']} {'; '.join(n.get('traits', []))} {'Secret: ' + n['secrets'] if secrets and n.get('secrets') else ''}".strip()
             for n in world.nodes if n["key"] in held]
    for e, _ in world.edges:
        if {e["source"], e["target"]} & held:
            notes = ["over now"] if e.get("time") == "past" else []
            notes += ["only a rumour"] if e.get("certainty") else []
            notes += [f"{k} {e[k]['year']}" for k in ("since", "until") if k in e]
            notes += ["known only to " + " and ".join(title[k] for k in e["audiences"])] if e.get("audiences") else []
            lines.append(f"{title[e['source']]} {e['predicate']} {title[e['target']]}" + (f" ({', '.join(notes)})" if notes else ""))
    return "\n".join(lines)


def main(each, seed, mark="", building=22, asking=8):
    """`mark` names a second set of Worlds beside the first; its tasks go to tasks<mark>.jsonl."""
    settings, pairs = load()
    World.v2, World.v3 = bool(mark), mark in ("w", "m")
    Questions.MIX = Questions.MIX_W if World.v3 else Questions.MIX
    if not mark:
        shutil.rmtree(DATA / "worlds", ignore_errors=True)
    count, tasks = 0, []
    for name in sorted(settings):
        parts = settings[name]
        if not {"people", "settlements", "factions", "sites", "regions"} <= set(parts):
            continue
        for n in range(each):
            rng = random.Random(f"{seed}/{name}/{mark}{n}")
            world = World(f"{name}-{mark}{n}", parts, pairs, rng)
            if len(world.by["people"]) < 6 or len(world.by["settlements"]) < 2 or not world.by["regions"]:
                continue
            made = Tasks(world)
            for t in range(building):
                kind = rng.choices(list(MIX), MIX.values())[0]
                task = made.described(t % 2 == 1) if mark == "m" else made.make(kind)
                kind = task["kind"] if task and mark == "m" else kind
                if not task or len(set(map(bare, task["names"]))) != len(task["names"]):
                    continue
                task.update(kind=kind, id=f"{world.id}/b{t:02}", world=world.id,
                            context=task.get("context") or context(world, {"names": task["names"] + [task["hidden"]]} if "hidden" in task else task, rng))
                tasks.append(task)
            for t, task in enumerate(Questions(world, clean).make(asking)):
                task["names_needed"] = task["names"] + [made.title(k) for k in task["cite"] + task.pop("also", [])]
                keys = context(world, {"names": task["names_needed"]}, rng)
                task.update(id=f"{world.id}/q{t:02}", world=world.id, context=keys, lore=lore(world, keys, task.get("secrets")))
                tasks.append(task)
            folder = DATA / "worlds" / world.id
            folder.mkdir(parents=True, exist_ok=True)
            (folder / "facts.json").write_text(json.dumps(world.facts(), ensure_ascii=False), encoding="utf-8")
            count += 1
    with (DATA / f"tasks{mark}.jsonl").open("w", encoding="utf-8") as f:
        for t in tasks:
            f.write(json.dumps(t, ensure_ascii=False) + "\n")
    print(count, "Worlds,", len(tasks), "tasks")


if __name__ == "__main__":
    main(int(sys.argv[1]), int(sys.argv[2]), *sys.argv[3:4], *map(int, sys.argv[4:]))
