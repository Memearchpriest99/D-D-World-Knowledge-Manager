"""Generates unrelated filler Nodes for the benchmark Worlds (ADR 0033).

Each filler Node has a generated name and hook, and is linked only to other filler Nodes, so no question's answer
changes. A candidate is refused when its title or hook holds a spelling any question uses, a number, or a name
already taken, so the filler cannot give a wrong value or an answer away.
"""
import random
import re

REGION_A = ["Ashen", "Briar", "Cinder", "Dusk", "Elder", "Fallow", "Gloam", "Lichen", "Marl", "Nettle", "Opal", "Reedy"]
REGION_B = ["Heath", "Wolds", "Scarps", "Moors", "Commons", "Downs", "Flats", "Dunes"]
SETTLE_A = ["Ald", "Brem", "Cort", "Dunn", "Esk", "Gorse", "Hob", "Ivel", "Jorn", "Kell", "Lorn", "Mosk", "Nevin",
            "Orrel", "Pask", "Quarl", "Rusk", "Sild", "Tolm", "Ullin", "Vesk", "Wend", "Yarrow", "Zorn", "Bramble",
            "Dapple", "Eldan", "Havel", "Murrow", "Sable", "Tarrant"]
SETTLE_B = ["by", "ham", "wick", "stead", "thorpe", "mere", "holt", "dale", "fold", "ness"]
FIRST = ["Alder", "Bryn", "Corwen", "Dessa", "Elsbeth", "Fenn", "Gwyn", "Hollis", "Imke", "Jarrow", "Liesl", "Mattis",
         "Nell", "Oona", "Piran", "Quinta", "Rhodri", "Sabine", "Ulla", "Vance", "Wilmot", "Xenia", "Yves", "Zara"]
LAST = ["Brack", "Crowe", "Ebbing", "Farrow", "Greaves", "Hatch", "Ingram", "Joss", "Kettering", "Lusk", "Mull", "Nash",
        "Pryor", "Rudd", "Sowerby", "Tilley", "Upton", "Vail", "Whitlow", "Yeo"]
CREATURE = ["Mossback Toad", "Thornling", "Brindle Newt", "Sedge Moth", "Gloam Crawler", "Dapplewing",
            "Rattlecoil", "Bogmoth", "Fenreed Otter", "Cinderfin", "Mistwing Owl", "Marl Adder"]
ARTIFACT = ["Ivory Comb", "Ribbon Compass", "Reed Flute", "Pewter Sundial", "Velvet Ledger", "Copper Thimble",
            "Glass Abacus", "Oakleaf Seal"]
POI = ["Drowned Orchard", "Sunken Granary", "Ember Cistern", "Hushed Quarry", "Glimmer Cairn", "Crooked Spire",
       "Mirrored Well", "Nettle Barrow"]
FACTION = ["Guild of Ropewalkers", "Ferrier Brotherhood", "Mill Wardens", "Thimble Fellowship",
           "Orchard Stewards", "Blackthorn Lodge", "Kiln Masons", "Harvest Lodge"]
ADJ = ["dry", "misty", "quiet", "sunlit", "reedy", "terraced", "lichen-grey", "old", "steep", "wind-cut", "tidy"]
FEATURE = ["sheep pens", "honey stalls", "bell-less towers", "orchards", "quarries", "eel traps", "tin roofs",
           "chalk pits", "ropewalks", "watermills", "herb gardens", "marsh fires", "brick kilns", "dovecotes"]
TRAIT = ["Moss on the gates", "Doors painted green", "Hives along the wall", "A tithe of thread", "Lanterns on poles"]
KIND_WEIGHTS = [("Person", 30), ("Village", 14), ("Town", 6), ("Creature", 10), ("Artifact/Object", 10),
                ("Dungeon/POI", 10), ("Faction", 8)]
NUMBER_WORDS = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"]


def _refused(text, avoid):
    lowered = text.lower()
    if re.search(r"\d", text):
        return True
    for spelling in avoid:
        pattern = r"(?<![a-z])" + re.escape(spelling.lower()) + r"(?![a-z])"
        if re.search(pattern, lowered):
            return True
    for word in NUMBER_WORDS:
        if re.search(r"(?<![a-z])" + word + r"(?![a-z])", lowered):
            return True
    return False


def _pick_kind(rnd):
    total = sum(w for _, w in KIND_WEIGHTS)
    roll = rnd.uniform(0, total)
    for kind, weight in KIND_WEIGHTS:
        roll -= weight
        if roll <= 0:
            return kind
    return KIND_WEIGHTS[-1][0]


PREFIX = ["Old", "Little", "Grey", "Lower", "Upper", "Far", "Quiet", "Long", "Red", "Low", "Pale", "Narrow"]


def _settlement(rnd):
    return rnd.choice(SETTLE_A) + rnd.choice(SETTLE_B)


def _name_for(kind, rnd):
    if kind == "Person":
        return f"{rnd.choice(FIRST)} {rnd.choice(LAST)}"
    if kind in ("Village", "Town"):
        return _settlement(rnd)
    pools = {"Creature": CREATURE, "Artifact/Object": ARTIFACT, "Dungeon/POI": POI, "Faction": FACTION}
    base = rnd.choice(pools[kind])
    return f"{rnd.choice(PREFIX)} {base} of {_settlement(rnd)}"


def _hook(kind, rnd):
    if kind == "Person":
        return f"{rnd.choice(ADJ).capitalize()} keeper of {rnd.choice(FEATURE)} in a small town."
    if kind in ("Village", "Town"):
        return f"{rnd.choice(ADJ).capitalize()} place known for its {rnd.choice(FEATURE)}."
    if kind == "Creature":
        return f"{rnd.choice(ADJ).capitalize()} beast that haunts the {rnd.choice(FEATURE)}."
    if kind == "Artifact/Object":
        return f"{rnd.choice(ADJ).capitalize()} keepsake passed between the {rnd.choice(FEATURE)}."
    if kind == "Dungeon/POI":
        return f"{rnd.choice(ADJ).capitalize()} ruin near the {rnd.choice(FEATURE)}."
    return f"{rnd.choice(ADJ).capitalize()} society of the {rnd.choice(FEATURE)}."


def filler_nodes(count, seed, avoid, region_names=None):
    """Returns {"nodes": [...], "edges": [...]} with `count` filler Nodes, each named and hooked so that no word in
    `avoid` (case-insensitive, whole words) appears, and no number. `region_names` is unused and kept for callers."""
    rnd = random.Random(seed)
    avoid = set(avoid)
    used = set()
    nodes, edges = [], []
    regions = []
    settlements = []
    keys = iter(range(1, 10**9))

    def unique(kind):
        for _ in range(5000):
            name = _name_for(kind, rnd)
            title = name
            if kind == "Dungeon/POI" or kind == "Faction" or kind == "Artifact/Object":
                title = name
            if kind in ("Village", "Town") and rnd.random() < 0.3:
                title = name
            hook = _hook(kind, rnd)
            if title in used or _refused(title, avoid) or _refused(hook, avoid):
                continue
            used.add(title)
            return title, hook
        raise RuntimeError("could not make a unique filler Node")

    def add(kind, title, hook, labels):
        key = f"f{next(keys):04d}"
        node = {"key": key, "title": title, "labels": labels, "hook": hook}
        if rnd.random() < 0.2:
            node["traits"] = [rnd.choice(TRAIT)]
        nodes.append(node)
        return key

    # Regions first, so every settlement and place has one to sit in.
    region_count = max(3, count // 30)
    for _ in range(region_count):
        for _ in range(5000):
            title = f"The {rnd.choice(REGION_A)} {rnd.choice(REGION_B)}"
            hook = f"A stretch of {rnd.choice(FEATURE)} and {rnd.choice(ADJ)} hills."
            if title not in used and not _refused(title, avoid) and not _refused(hook, avoid):
                used.add(title)
                break
        else:
            raise RuntimeError("could not make a region")
        regions.append(add("Region", title, hook, ["Region"]))
        if len(nodes) >= count:
            break

    while len(nodes) < count:
        kind = _pick_kind(rnd)
        title, hook = unique(kind)
        labels = [kind]
        key = add(kind, title, hook, labels)
        if kind in ("Village", "Town"):
            edges.append({"source": key, "target": rnd.choice(regions), "predicate": "located in",
                          "containment": True})
            settlements.append(key)
        elif kind == "Person" and settlements:
            edges.append({"source": key, "target": rnd.choice(settlements), "predicate": "lives in",
                          "containment": True})
        elif kind == "Faction" and settlements:
            edges.append({"source": key, "target": rnd.choice(settlements), "predicate": "based in",
                          "containment": True})
        elif kind in ("Artifact/Object", "Dungeon/POI") and settlements:
            edges.append({"source": key, "target": rnd.choice(settlements), "predicate": "found near",
                          "containment": True})
        elif kind == "Creature":
            edges.append({"source": key, "target": rnd.choice(regions), "predicate": "haunts"})
    return {"nodes": nodes[:count], "edges": [e for e in edges if e["source"] in {n["key"] for n in nodes[:count]}]}
