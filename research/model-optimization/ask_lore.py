"""Draws answering tasks with known answers from a World made by compose.py. `ask` is what the DM wants to know and `truth`
the answer, both for the model that words them; `facts`, `cite` and `needs` are as in questions.json."""
import re
from collections import defaultdict


def spellings(title):
    short = re.sub(r"^[Tt]he ", "", title)
    return [title] if short == title else [title, short]


class Questions:
    def __init__(self, world, clean):
        self.w, self.rng, self.t, self.clean = world, world.rng, {n["key"]: n for n in world.nodes}, clean
        self.edges = [e for e, r in world.edges if r and "audiences" not in e]
        self.out = defaultdict(list)
        for e, r in world.edges:
            self.out[(e["target"], e["predicate"])].append(e)

    def title(self, key):
        return self.t[key]["title"]

    def base(self, type_, ask, truth, keys, cite, facts=None, **more):
        return {"type": type_, "ask": ask, "truth": truth, "names": [self.title(k) for k in keys], "needs": list(dict.fromkeys(keys + cite)),
                "cite": cite, "facts": [spellings(self.title(k)) for k in cite] if facts is None else facts, "answerable": True, **more}

    def alone(self, e):
        """No other relationship reads the same from the same end, so the question has one answer."""
        return (len([f for f in self.out[(e["target"], e["predicate"])]]) == 1,
                len([f for f in self.edges if f["source"] == e["source"] and f["predicate"] == e["predicate"]]) == 1)

    def when(self, e):
        words = " This is over now." if e.get("time") == "past" else ""
        if e.get("certainty") == "rumor":
            words += " This is only a rumour."
        return words

    def relationship(self):
        e = self.rng.choice(self.edges)
        by_source, by_target = self.alone(e)
        a, b = e["source"], e["target"]
        truth = f"{self.title(a)} {e['predicate']} {self.title(b)}.{self.when(e)}"
        type_ = "rumor" if e.get("certainty") == "rumor" else "relationship"
        if by_source and self.rng.random() < 0.5:
            return self.base(type_, f"Who or what \"{e['predicate']} {self.title(b)}\"?", truth, [b], [a])
        if by_target:
            return self.base(type_, f"\"{self.title(a)} {e['predicate']}\" whom or what?", truth, [a], [b])

    def direct(self):
        n = self.rng.choice([n for n in self.w.nodes if n["hook"]])
        return self.base("direct", f"What {n['title']} is or is known for.", f"{n['title']}: {n['hook']}", [n["key"]], [n["key"]], facts=[], loose=n["hook"])

    def chain(self):
        for _ in range(30):
            e = self.rng.choice(self.edges)
            nexts = [f for f in self.edges if f["source"] == e["target"] and f["target"] != e["source"]]
            if e.get("time") == "past" or e.get("certainty") or not nexts or not self.alone(e)[1]:
                continue
            f = self.rng.choice(nexts)
            if f.get("time") == "past" or f.get("certainty") or not self.alone(f)[1]:
                continue
            a, b, c = e["source"], e["target"], f["target"]
            return self.base("chain", f"Take the one of which it holds that {self.title(a)} {e['predicate']} it (do not name it in the question). "
                             f"Whom or what does that one \"{f['predicate']}\"?",
                             f"{self.title(a)} {e['predicate']} {self.title(b)}, and {self.title(b)} {f['predicate']} {self.title(c)}.", [a], [c], hidden=self.title(b), also=[b])

    def time(self):
        dated = [e for e in self.edges if "since" in e or "until" in e]
        if not dated:
            return None
        e = self.rng.choice(dated)
        field = self.rng.choice([k for k in ("since", "until") if k in e])
        a, b, year = e["source"], e["target"], e[field]["year"]
        return self.base("time", f"In which year it {'began' if field == 'since' else 'ended'} that {self.title(a)} {e['predicate']} {self.title(b)}.",
                         f"{self.title(a)} {e['predicate']} {self.title(b)}; it {'began' if field == 'since' else 'ended'} in the year {year}.", [a, b], [a], facts=[[str(year)]])

    def list(self):
        groups = [(k, v) for k, v in self.out.items() if 2 <= len(v) <= 5 and k[1] != "located in" and not any("audiences" in e or "certainty" in e for e in v)]
        if not groups:
            return None
        (target, predicate), edges = self.rng.choice(groups)
        keys = [e["source"] for e in edges]
        return self.base("list", f"Everyone (or everything) of whom it holds: \"{predicate} {self.title(target)}\". Ask for all of them.",
                         f"{', '.join(self.title(k) for k in keys)}: each {predicate} {self.title(target)}.", [target], keys)

    def secret(self):
        held = [n for n in self.w.nodes if n.get("secrets")]
        if not held:
            return None
        n = self.rng.choice(held)
        return self.base("secret", f"What {n['title']} is hiding.", f"{n['title']}'s secret: {n['secrets']}", [n["key"]], [n["key"]], facts=[n["telltales"]], secrets=True)

    def unanswerable(self):
        n = self.rng.choice(self.w.nodes)
        lines = [f"{self.title(e['source'])} {e['predicate']} {self.title(e['target'])}" for e, _ in self.w.edges if n["key"] in (e["source"], e["target"])]
        known = " ".join([n["hook"], *n.get("traits", []), "; ".join(lines)])
        task = self.base("unanswerable", f"Something natural to ask about {n['title']} that the lore does not say: a name, a date, a number, a reason, a relative or a place. "
                         f"The lore says only this: {known}", "I don't have that in your world", [n["key"]], [], facts=[])
        task["answerable"] = False
        return task

    MIX = {"relationship": 30, "direct": 12, "chain": 14, "time": 10, "list": 12, "secret": 5, "unanswerable": 17}

    def make(self, count):
        out = []
        for kind in self.rng.choices(list(self.MIX), self.MIX.values(), k=count):
            if self.edges and (task := getattr(self, kind)()):
                out.append(task)
        return out
