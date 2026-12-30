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

    def live(self, e):
        return e.get("time") != "past" and "certainty" not in e

    def path(self):
        """Three relationships in a row, each read in the direction that has one answer."""
        def steps(key):
            out = []
            for e in self.edges:
                if self.live(e) and e["source"] == key and self.alone(e)[1]:
                    out.append((e["target"], f"the one that it \"{e['predicate']}\""))
                if self.live(e) and e["target"] == key and self.alone(e)[0]:
                    out.append((e["source"], f"the one that \"{e['predicate']}\" it"))
            return out
        for _ in range(40):
            keys, words = [self.rng.choice(self.w.nodes)["key"]], []
            for _ in range(self.rng.choice([2, 2, 3])):
                onward = [s for s in steps(keys[-1]) if s[0] not in keys]
                if not onward:
                    break
                key, how = self.rng.choice(onward)
                keys.append(key), words.append(how)
            else:
                lines = [f"{self.title(e['source'])} {e['predicate']} {self.title(e['target'])}" for a, b in zip(keys, keys[1:])
                         for e in self.edges if {e["source"], e["target"]} == {a, b}]
                hidden = [self.title(k) for k in keys[1:-1]]
                return self.base("chain", f"Start at {self.title(keys[0])}. From there go to {', and from that one to '.join(words)}. Which one is that? "
                                 f"The question names only {self.title(keys[0])} and describes the ones between.",
                                 "; ".join(lines) + f". So it is {self.title(keys[-1])}.", [keys[0]], [keys[-1]], hidden=hidden[0], hidden_too=hidden[1:], also=keys[1:-1])

    def held(self):
        """Who held a place that passed from one to the next: in a year, before the present holder, or now."""
        if not self.w.passed:
            return None
        target, relation, holders = self.rng.choice(self.w.passed)
        at = self.rng.randrange(len(holders))
        key, since, until = holders[at]
        others = "; ".join(f"{self.title(k)} from {a} until {b or 'now'}" for k, a, b in holders)
        what = f"\"{relation['phrase']} {self.title(target)}\""
        said = f"{what}: {others}. So the answer is {self.title(key)}."
        kind = self.rng.choice(["year", "year", "before", "now"] if at + 1 < len(holders) else ["year", "now"])
        if kind == "before":
            later = holders[at + 1][0]
            return self.base("time", f"Of whom {what} was true just before {self.title(later)}.", said, [target, later], [key])
        if kind == "now":
            return self.base("time", f"Of whom {what} is true today.", f"{what}: {others}. So the answer is {self.title(holders[-1][0])}.", [target], [holders[-1][0]])
        last = until or self.w.year
        year = self.rng.randint(since + 1, last - 1) if last - since > 2 else since
        return self.base("time", f"Of whom {what} was true in the year {year}.", said, [target], [key], also=[k for k, _, _ in holders])

    def group(self):
        groups = [(k, [e["source"] for e in v]) for k, v in self.out.items() if 2 <= len(v) <= 6 and k[1] != "located in" and all(self.live(e) and "audiences" not in e for e in v)]
        self.rng.shuffle(groups)
        return groups

    def count(self):
        for (target, predicate), keys in self.group():
            if len(keys) <= 5:
                number = {2: "two", 3: "three", 4: "four", 5: "five"}[len(keys)]
                return self.base("list", f"How many there are of whom it holds \"{predicate} {self.title(target)}\", and their names.",
                                 f"There are {number}: {', '.join(self.title(k) for k in keys)}.", [target], keys, facts=[[number, str(len(keys))]] + [spellings(self.title(k)) for k in keys])

    def membership(self):
        """Those of a group who also have, or do not have, a second relationship."""
        for (target, predicate), keys in self.group():
            for (other, second), more in self.group():
                both = [k for k in keys if k in more]
                rest = [k for k in keys if k not in more]
                if other == target or not both or not rest:
                    continue
                without = self.rng.random() < 0.45
                chosen = rest if without else both
                return self.base("membership", f"Which of those of whom it holds \"{predicate} {self.title(target)}\" "
                                 f"{'do not also' if without else 'also'} have \"{second} {self.title(other)}\".",
                                 f"\"{predicate} {self.title(target)}\": {', '.join(self.title(k) for k in keys)}. Of these, \"{second} {self.title(other)}\": "
                                 f"{', '.join(self.title(k) for k in both)}. So the answer is {', '.join(self.title(k) for k in chosen)}.", [target, other], chosen, also=keys)

    def but(self):
        """A list that leaves one of them out."""
        for (target, predicate), keys in self.group():
            if len(keys) >= 3:
                out = self.rng.choice(keys)
                left = [k for k in keys if k != out]
                return self.base("list", f"All of whom it holds \"{predicate} {self.title(target)}\", leaving out {self.title(out)}.",
                                 f"Without {self.title(out)}: {', '.join(self.title(k) for k in left)}.", [target, out], left)

    def knows(self):
        held = [e for e, r in self.w.edges if r and "audiences" in e]
        if not held:
            return None
        e = self.rng.choice(held)
        fact = f"{self.title(e['source'])} {e['predicate']} {self.title(e['target'])}"
        return self.base("secret", f"Who knows about this, which is known only to some: {fact}. Ask who is in on it.",
                         f"Known only to {' and '.join(self.title(k) for k in e['audiences'])}: {fact}.", [e["source"], e["target"]], e["audiences"])

    def event(self):
        dated = [n for n in self.w.nodes if "start" in n]
        if not dated:
            return None
        n = self.rng.choice(dated)
        return self.base("time", f"In which year this happened: {n['title']}. ({n['hook']})", f"{n['title']} was in the year {n['start']['year']}.",
                         [n["key"]], [n["key"]], facts=[[str(n["start"]["year"])]])

    MIX_W = {"relationship": 8, "direct": 3, "path": 24, "time": 4, "held": 18, "list": 6, "count": 9, "but": 8, "membership": 20, "secret": 2, "knows": 9, "event": 7, "unanswerable": 9}
    MIX = {"relationship": 12, "direct": 6, "path": 24, "time": 5, "held": 20, "list": 6, "count": 8, "but": 7, "membership": 18, "secret": 3, "unanswerable": 14}

    def make(self, count):
        out = []
        for kind in self.rng.choices(list(self.MIX), self.MIX.values(), k=count):
            if self.edges and (task := getattr(self, kind)()):
                out.append(task)
        return out
