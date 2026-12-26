"""Writes facts.json and questions.json for The Quellan Basin (700 Nodes, ADR 0033).

Run: python make_world.py   (from this folder). The core setting is written by hand below; the rest of the 700
Nodes are generated filler that touches no question's answer.
"""
import importlib.util
import json
import os
import random

HERE = os.path.dirname(os.path.abspath(__file__))
TOTAL = 700

MONTHS = ["Thawmonth", "Sedgemonth", "Gildmonth", "Brackmonth", "Dimmonth", "Coldmonth"]


def D(year, month=None, day=None):
    d = {"year": year}
    if month:
        d["month"] = month
    if day:
        d["day"] = day
    return d


def N(key, title, labels, hook, traits=None, secrets=None, telltales=None, start=None):
    n = {"key": key, "title": title, "labels": labels, "hook": hook}
    if traits:
        n["traits"] = traits
    if secrets:
        n["secrets"] = secrets
        n["telltales"] = telltales
    if start:
        n["start"] = start
    return n


def E(src, tgt, pred, cont=False, time=None, cert=None, since=None, until=None, aud=None):
    e = {"source": src, "target": tgt, "predicate": pred}
    if cont:
        e["containment"] = True
    if time:
        e["time"] = time
    if cert:
        e["certainty"] = cert
    if since:
        e["since"] = since
    if until:
        e["until"] = until
    if aud:
        e["audiences"] = aud
    return e


CORE_NODES = [
    N("w_bells", "Bells Keep Their Names", ["World Rules"], "A bell cast with a name keeps that name until it cracks."),
    N("w_coin", "Coins Mute Bells", ["World Rules"], "A bell cast with a dead man's coin will not ring."),
    # Regions
    N("glassmere", "The Glassmere", ["Region"], "A lake marsh whose reed beds catch the morning light."),
    N("quill", "The Quill Downs", ["Region"], "Chalk hills cut by sheep tracks."),
    N("sable", "The Sable Wood", ["Region"], "Dark pine forest where the charcoal burners work."),
    N("brinn", "The Brinn Flats", ["Region"], "Flat grain country where the Orme splits into channels."),
    N("ostrel", "The Ostrel Peaks", ["Region"], "Steep granite peaks with copper seams, whose smelters burn peat."),
    N("tarncoast", "The Tarn Coast", ["Region"], "Salt flats and harbours along the southern sea."),
    # Settlements
    N("lysk", "Lysk", ["City"], "Walled capital of Maren, where the bell foundries stand."),
    N("corran", "Corran", ["City"], "Ducal seat on the Orme, home of the cartographers."),
    N("pell", "Pell", ["Town"], "A salt port on the southern sea."),
    N("wexbury", "Wexbury", ["Town"], "Seat of the League's council, among vineyards."),
    N("brackford", "Brackford", ["Town"], "A market town of wool and candles."),
    N("kettlesford", "Kettlesford", ["Village"], "A fen village famous for its eel weirs."),
    N("coppergap", "Coppergap", ["Town"], "A copper mining town in the peaks, whose smelters burn peat."),
    # Polities and factions
    N("maren", "Kingdom of Maren", ["Kingdom"], "A river kingdom of bell towers, ruled from Lysk.",
      traits=["Silver bell on blue field"]),
    N("orvane", "Duchy of Orvane", ["Kingdom"], "A marsh-edged duchy with a stag on its arms.",
      traits=["Gold stag on green"]),
    N("tarn", "Tarn Republic", ["Faction"], "A salt republic that elects a consul every six years."),
    N("league", "The Wexbury League", ["Faction"], "A league of vineyard towns with a council."),
    N("maren_council", "The Privy Council of Maren", ["Faction"], "The queen's advisers, who meet in the Lysk palace."),
    N("pell_council", "The Pell Harbour Council", ["Faction"], "Harbour officials who govern Pell between consuls."),
    N("tarn_navy", "The Tarn Navy", ["Faction"], "A small fleet that guards the salt lanes."),
    N("bellwrights", "The Bellwright Guild", ["Faction"], "Bell founders who cast every bell in Maren."),
    N("saltwardens", "The Saltwardens", ["Faction"],
      "Salt merchants of Pell who carry a horn salt spoon as proof of standing."),
    N("tanners", "The Corran Tanners' Guild", ["Faction"], "Leather workers who buy the cured hides of the coast."),
    N("horse", "The Orvane Light Horse", ["Faction"], "The duchy's mounted riders, who keep the marsh roads."),
    N("ambry", "House Ambry", ["Faction"], "A wine-trading house with vineyards above Wexbury."),
    # Vessels
    N("sparrowhawk", "Sparrowhawk", ["Vessel"], "A fast cutter that runs the Orme delta. Usually carries cured hides.",
      traits=["Black sails"]),
    N("tallow_gull", "Tallow Gull", ["Vessel"], "An old merchant cog, retired to the Brinn ferries."),
    N("morrow_gull", "Morrow Gull", ["Vessel"], "A navy cutter that patrols the salt lanes."),
    N("ember_crane", "Ember Crane", ["Vessel"], "A navy galley with a red crane painted on her bow."),
    # Places and objects
    N("glass_crypt", "The Glass Crypt", ["Dungeon/POI"], "A crypt of green glass beneath the peaks."),
    N("chapel_sunk", "The Sunken Chapel", ["Dungeon/POI"], "A drowned chapel said to lie under the Coppergap workings."),
    N("mill_gate", "Mill Gate", ["Dungeon/POI"], "The gate nearest the flour mills."),
    N("brass_gate", "Brass Gate", ["Dungeon/POI"], "The gate of the bell founders' yards."),
    N("weir_gate", "Weir Gate", ["Dungeon/POI"], "The gate beside the river weirs."),
    N("hushing", "The Hushing Bell", ["Artifact/Object"], "Its strike silences wolves for a league around.",
      secrets="The Bellwrights ring it over the crypts of Lysk to keep the dead quiet.",
      telltales=["keep the dead quiet"]),
    N("aude_bell", "The Bell of Saint Aude", ["Artifact/Object"],
      "The founders' first bell, said to be lost in the peaks."),
    N("saint_aude", "Saint Aude", ["Deity"], "Patron of bells; her feast closes the founders' year."),
    # Events
    N("ev_charter", "The Sworn Charter of Wexbury", ["Event"], "The League's towns renewed their old charter at Wexbury.",
      start=D(1020, "Sedgemonth", 3)),
    N("ev_collapse", "The Coppergap Collapse", ["Event"], "A mine gallery fell in and the pits were shut.",
      secrets="Ruel's men set the timbers alight to shut the mine.", telltales=["set the timbers alight"],
      start=D(1049, "Sedgemonth", 10)),
    # People
    N("eamon", "King Eamon Vask", ["Person"], "Ruled Maren until his death in the year 1040 AR."),
    N("ottilie", "Queen Ottilie Vask", ["Person"], "Widow of King Eamon, crowned at Lysk."),
    N("anselm", "Prince Anselm Vask", ["Person"], "Son of Queen Ottilie and heir to Maren.",
      secrets="Anselm is Halvard's son, not Eamon's.", telltales=["Halvard's son"]),
    N("ysa", "Princess Ysa Vask", ["Person"], "Eldest daughter of Queen Ottilie, heir until her death in the year 1036 AR."),
    N("sefton", "Master Sefton Gale", ["Person"], "Scholar who tutors Prince Anselm in the Lysk palace."),
    N("halvard", "Duke Halvard Ostrom", ["Person"], "Ruler of Orvane since the year 1030 AR."),
    N("teodric", "Duke Teodric Ostrom", ["Person"], "Ruled Orvane until the year 1030 AR."),
    N("lucan", "Lucan Ostrom", ["Person"], "Elder son of Duke Halvard Ostrom."),
    N("edwin", "Edwin Ostrom", ["Person"], "Younger son of Duke Halvard Ostrom."),
    N("mirela", "Mirela Tench", ["Person"], "Spymaster to Duke Halvard, who keeps her reports in cipher."),
    N("cobb", "Cobb Tench", ["Person"], "A bold sailor and the brother of Mirela Tench."),
    N("osric", "Osric Fell", ["Person"], "Former spymaster to Duke Halvard, rumoured dead.",
      secrets="Osric Fell did not die: he keeps the Glass Crypt under another name.",
      telltales=["under another name"]),
    N("gerda", "Gerda Holm", ["Person"], "Master of the Bellwright Guild in Lysk."),
    N("tobin", "Tobin Ashe", ["Person"], "A bell founder on the Bellwright council, who rides as courier for the duke."),
    N("pim", "Pim Harlow", ["Person"], "A bell founder on the Bellwright council."),
    N("ruel", "Warden Ruel Dacey", ["Person"], "Warden of the Saltwardens at Pell.",
      secrets="Ruel Dacey pulls the consul's strings from behind her chair.",
      telltales=["from behind her chair"]),
    N("ninian", "Ninian Pardo", ["Person"], "A Saltwarden who sits on the Pell council."),
    N("lidia", "Consul Lidia Marrow", ["Person"],
      "Consul of the Tarn Republic since the year 1060 AR. She refuses to drink barley beer at council."),
    N("dorn", "Dorn Abel", ["Person"],
      "Former warden of the Saltwardens and consul of the Tarn Republic until the year 1060 AR."),
    N("hesper", "Hesper Lund", ["Person"], "Warden of the Saltwardens at Pell until the year 1047 AR."),
    N("dagny", "Dagny Roe", ["Person"], "Captain of the Morrow Gull, who also sits on the Pell council."),
    N("wyn", "Wyn Ostler", ["Person"], "Captain of the Ember Crane."),
    N("hanne", "Hanne Brask", ["Person"], "Captain of the Coppergap miners and a League delegate."),
    N("gil", "Gil Ostrey", ["Person"], "Captain of the Coppergap miners' second crew."),
    N("lenna", "Lenna Quarry", ["Person"], "A Saltwarden who sits on the League council."),
    N("hester", "Hester Wand", ["Person"], "A League council member and a Wexbury vintner."),
    N("ida", "Ida Borrow", ["Person"], "Master of the Corran Tanners' Guild, who lives in Kettlesford."),
    N("aubrin", "Aubrin Vell", ["Person"], "Drafted the Sworn Charter of Wexbury."),
    N("dal", "Captain Imre Dal", ["Person"], "Former commander of the Orvane Light Horse until the year 1058 AR."),
    N("sallow", "Captain Wren Sallow", ["Person"], "Commander of the Orvane Light Horse since the year 1058 AR."),
    N("hale", "Hale Varr", ["Person"], "A rider of the Orvane Light Horse."),
    N("jessamy", "Jessamy Pike", ["Person"], "A rider of the Orvane Light Horse, once a Saltwarden."),
    N("dorian", "Dorian Vex", ["Person"], "A Pell clerk who keeps the Saltwardens' ledgers."),
]

CORE_EDGES = [
    # Places
    E("lysk", "glassmere", "located in", cont=True),
    E("kettlesford", "glassmere", "located in", cont=True),
    E("corran", "brinn", "located in", cont=True),
    E("pell", "tarncoast", "located in", cont=True),
    E("wexbury", "quill", "located in", cont=True),
    E("brackford", "quill", "located in", cont=True),
    E("coppergap", "ostrel", "located in", cont=True),
    E("glass_crypt", "ostrel", "located in", cont=True),
    E("chapel_sunk", "coppergap", "located in", cont=True, cert="rumor"),
    E("mill_gate", "lysk", "located in", cont=True),
    E("brass_gate", "lysk", "located in", cont=True),
    E("weir_gate", "lysk", "located in", cont=True),
    E("horse", "orvane", "located in", cont=True),
    E("bellwrights", "lysk", "located in", cont=True),
    E("maren_council", "lysk", "located in", cont=True),
    E("pell_council", "pell", "located in", cont=True),
    E("saltwardens", "pell", "located in", cont=True),
    E("tanners", "corran", "located in", cont=True),
    E("hushing", "lysk", "kept in", cont=True),
    E("aude_bell", "glass_crypt", "is said to lie in", cont=True, cert="rumor"),
    E("ida", "kettlesford", "lives in", cont=True),
    # Seats and rule
    E("lysk", "maren", "seat of"),
    E("corran", "orvane", "seat of"),
    E("pell", "tarn", "seat of"),
    E("brackford", "league", "seat of", time="past", since=D(1001, "Thawmonth", 1), until=D(1015, "Sedgemonth", 2)),
    E("wexbury", "league", "seat of", since=D(1015, "Sedgemonth", 2)),
    E("eamon", "maren", "ruled", time="past", since=D(1001, "Thawmonth", 1), until=D(1040, "Brackmonth", 9)),
    E("ottilie", "maren", "rules", since=D(1040, "Brackmonth", 12)),
    E("ottilie", "eamon", "widow of"),
    E("ysa", "maren", "heir to", time="past", since=D(1005, "Sedgemonth", 2), until=D(1036, "Thawmonth", 4)),
    E("ysa", "ottilie", "daughter of"),
    E("anselm", "maren", "heir to", since=D(1036, "Thawmonth", 5)),
    E("anselm", "ottilie", "son of"),
    E("sefton", "anselm", "tutors"),
    E("sefton", "maren_council", "sits on"),
    E("gerda", "maren_council", "sits on"),
    E("teodric", "orvane", "ruled", time="past", since=D(1001, "Thawmonth", 1), until=D(1030, "Gildmonth", 2)),
    E("halvard", "orvane", "rules", since=D(1030, "Gildmonth", 2)),
    E("lucan", "halvard", "son of"),
    E("edwin", "halvard", "son of"),
    E("osric", "halvard", "spymaster to", time="past", since=D(1030, "Gildmonth", 3), until=D(1050, "Dimmonth", 1)),
    E("mirela", "halvard", "spymaster to", since=D(1050, "Dimmonth", 2)),
    E("osric", "teodric", "poisoned", cert="rumor"),
    E("cobb", "mirela", "brother of"),
    E("cobb", "tallow_gull", "captained", time="past", since=D(1042, "Coldmonth", 1), until=D(1052, "Thawmonth", 1)),
    E("cobb", "sparrowhawk", "captains", since=D(1052, "Thawmonth", 2)),
    E("sparrowhawk", "tanners", "delivers hides to"),
    E("sparrowhawk", "pell", "smuggles salt out of", aud=["cobb", "mirela"]),
    E("tanners", "ida", "is mastered by"),
    E("mirela", "kettlesford", "pays eel-weir smugglers in", cert="rumor"),
    E("ambry", "tarn_navy", "secretly funds", cert="rumor"),
    E("ambry", "wexbury", "owns vineyards above"),
    E("tarn_navy", "ember_crane", "operates"),
    E("tarn_navy", "morrow_gull", "operates"),
    E("dagny", "morrow_gull", "captains"),
    E("wyn", "ember_crane", "captains"),
    E("saint_aude", "bellwrights", "patron of"),
    E("ev_charter", "wexbury", "sworn at"),
    E("aubrin", "ev_charter", "wrote"),
    E("ev_collapse", "coppergap", "closed"),
    # Guilds and councils
    E("gerda", "bellwrights", "masters"),
    E("tobin", "bellwrights", "sits on council of"),
    E("pim", "bellwrights", "sits on council of"),
    E("tobin", "orvane", "couriers for"),
    E("pim", "ambry", "member of"),
    E("ruel", "saltwardens", "wardens", since=D(1047, "Thawmonth", 5)),
    E("ruel", "pell_council", "sits on"),
    E("ninian", "saltwardens", "member of"),
    E("ninian", "pell_council", "sits on"),
    E("dagny", "pell_council", "sits on"),
    E("hesper", "saltwardens", "wardened", time="past", since=D(1040, "Brackmonth", 10), until=D(1047, "Thawmonth", 4)),
    E("dorn", "saltwardens", "wardened", time="past", since=D(1028, "Thawmonth", 1), until=D(1040, "Brackmonth", 10)),
    E("dorn", "tarn", "consul of", time="past", since=D(1050, "Gildmonth", 1), until=D(1060, "Gildmonth", 1)),
    E("lidia", "tarn", "consul of", since=D(1060, "Gildmonth", 2)),
    E("lidia", "dorn", "succeeded"),
    E("lidia", "league", "sits on council of"),
    E("lidia", "saltwardens", "takes money from", aud=["ruel", "dorian"], since=D(1060, "Gildmonth", 2)),
    E("dorian", "saltwardens", "keeps ledgers of"),
    E("hester", "league", "sits on council of"),
    E("lenna", "saltwardens", "member of"),
    E("lenna", "league", "sits on council of"),
    E("hanne", "coppergap", "captains the miners at"),
    E("hanne", "league", "delegate to"),
    E("gil", "coppergap", "captains the miners at"),
    E("sallow", "horse", "commands", since=D(1058, "Thawmonth", 3)),
    E("dal", "horse", "commanded", time="past", since=D(1040, "Thawmonth", 1), until=D(1058, "Thawmonth", 3)),
    E("hale", "horse", "rides with"),
    E("jessamy", "horse", "rides with"),
    E("jessamy", "saltwardens", "member of", time="past", since=D(1040, "Thawmonth", 1), until=D(1050, "Thawmonth", 1)),
]

ERAS = [
    {"name": "The Scattered Years", "primary": "after",
     "hook": "Before the charter, towns fought over every ford.", "secret": False},
    {"name": "The Charter Age", "start": {"year": 1}, "epoch": {"beforeLabel": "BR", "afterLabel": "AR", "yearZero": False},
     "primary": "after", "hook": "The age since the League's renewed charter.", "secret": False},
    {"name": "The Quiet Decline", "start": {"year": 1010}, "primary": "after",
     "hook": "Mines and granaries have begun to fail.", "secret": True,
     "dmSecret": "The Ostrel mines are emptied by the keeper of the Glass Crypt.",
     "telltales": ["keeper of the Glass Crypt"]},
]

CALENDAR = {
    "months": [{"name": m, "days": 36, "outsideWeek": False} for m in MONTHS],
    "weekdays": [], "daysPerWeek": 6,
    "present": {"year": 1062, "month": 3, "day": 14},
}

# Question specs: (type, question, facts, cite, forbidden, needs, secrets, answerable)
Q = []


def q(kind, text, facts, cite, forbidden, needs=None, secrets=False, answerable=True):
    Q.append((kind, text, facts, cite, forbidden, needs, secrets, answerable))


# Direct fact from one Node (7)
q("direct", "What is the Hushing Bell said to silence?", [["wolves", "wolf"]], ["hushing"], ["wind", "thunder", "rain"])
q("direct", "What do Saltwardens carry as proof of standing?", [["horn salt spoon", "salt spoon", "spoon"]],
  ["saltwardens"], ["ring", "staff", "sigil"])
q("direct", "Which port is the seat of the Tarn Republic?", [["Pell"]], ["pell"], ["Corran", "Lysk"])
q("direct", "Which drink does Consul Lidia Marrow refuse at council?", [["barley beer", "beer"]], ["lidia"],
  ["wine", "mead", "cider"])
q("direct", "What animal is on the arms of the Duchy of Orvane?", [["stag"]], ["orvane"], ["boar", "hawk", "bear"])
q("direct", "Which saint's feast closes the founders' year?", [["Saint Aude", "Aude"]], ["saint_aude"],
  ["Saint Corin", "Saint Lumen"])
q("direct", "What cargo does the Sparrowhawk usually carry?", [["cured hides", "hides"]], ["sparrowhawk"],
  ["copper ingots", "grain", "wool"])

# One relationship (9)
q("relationship", "Who is the heir to the throne of Maren?", [["Prince Anselm", "Anselm"]], ["anselm"],
  ["Eamon", "Ludovic"], needs=["maren", "anselm"])
q("relationship", "Who is the master of the Bellwright Guild?", [["Gerda Holm", "Gerda"]], ["gerda"],
  ["Tobin", "Pim"], needs=["bellwrights", "gerda"])
q("relationship", "Which ship does Cobb Tench captain?", [["Sparrowhawk"]], ["sparrowhawk"], ["Tallow Gull", "Ember Crane"],
  needs=["cobb", "sparrowhawk"])
q("relationship", "Who is the Saltwardens' warden at Pell?", [["Ruel Dacey", "Ruel"]], ["ruel"],
  ["Dorn Abel", "Hesper Lund"], needs=["saltwardens", "pell", "ruel"])
q("relationship", "Who tutors Prince Anselm?", [["Sefton Gale", "Sefton"]], ["sefton"], ["Gerda Holm", "Mirela Tench"],
  needs=["anselm", "sefton"])
q("relationship", "Which family owns the vineyards above Wexbury?", [["House Ambry", "Ambry"]], ["ambry"],
  ["Quarrie", "Ostrom"], needs=["wexbury", "ambry"])
q("relationship", "Who commands the Orvane Light Horse?", [["Captain Wren Sallow", "Wren Sallow", "Sallow"]], ["sallow"],
  ["Imre Dal", "Corin Vale"], needs=["horse", "sallow"])
q("relationship", "What is the capital of the Duchy of Orvane?", [["Corran"]], ["corran"], ["Lysk", "Pell"],
  needs=["orvane", "corran"])
q("relationship", "Who wrote the Sworn Charter of Wexbury?", [["Aubrin Vell", "Aubrin"]], ["aubrin"],
  ["Dorn Abel", "Teodric Ostrom"], needs=["ev_charter", "aubrin"])

# Chain of two or more relationships (14)
q("chain", "Which vessel is captained by the brother of the duke's spymaster?", [["Sparrowhawk"]], ["sparrowhawk"],
  ["Tallow Gull", "Morrow Gull"], needs=["halvard", "mirela", "cobb", "sparrowhawk"])
q("chain", "What is the seat of the kingdom ruled by the mother of Prince Anselm?", [["Lysk"]], ["lysk"],
  ["Corran", "Pell"], needs=["anselm", "ottilie", "maren", "lysk"])
q("chain", "What is the seat of the duchy ruled by the employer of Mirela Tench?", [["Corran"]], ["corran"],
  ["Lysk", "Wexbury"], needs=["mirela", "halvard", "orvane", "corran"])
q("chain", "Which town is the seat of the League that the delegate who captains Coppergap's miners represents?", [["Wexbury"]], ["wexbury"],
  ["Brackford", "Pell"], needs=["coppergap", "hanne", "league", "wexbury"])
q("chain", "Which village is home to the master of the guild that receives the cargo of the vessel captained by the "
           "brother of the duke's spymaster?", [["Kettlesford"]], ["kettlesford"], ["Brackford", "Corran"],
  needs=["halvard", "mirela", "cobb", "sparrowhawk", "tanners", "ida", "kettlesford"])
q("chain", "Who is the heir of the kingdom whose capital holds the Bellwright Guild?", [["Prince Anselm", "Anselm"]],
  ["anselm"], ["Ysa Vask", "Lucan Ostrom"], needs=["bellwrights", "lysk", "maren", "anselm"])
q("chain", "In which region is the seat of the League that Hanne Brask serves as a delegate to?",
  [["The Quill Downs", "Quill Downs"]], ["quill"], ["The Brinn Flats", "The Ostrel Peaks"],
  needs=["hanne", "league", "wexbury", "quill"])
q("chain", "Which saint patronises the guild that Gerda Holm masters?", [["Saint Aude", "Aude"]], ["saint_aude"],
  ["Saint Corin", "Saint Lumen"], needs=["gerda", "bellwrights", "saint_aude"])
q("chain", "What is the device on the banner of the realm whose heir Master Sefton Gale tutors?",
  [["silver bell"]], ["maren"], ["stag", "green"], needs=["sefton", "anselm", "maren"])
q("chain", "Who succeeded as consul the man who once wardened the Saltwardens?", [["Lidia Marrow", "Lidia"]], ["lidia"],
  ["Ruel Dacey", "Dorn Abel"], needs=["saltwardens", "dorn", "tarn", "lidia"])
q("chain", "In which realm is the bell that silences wolves kept?", [["Kingdom of Maren", "Maren"]], ["maren"], ["Orvane", "Tarn Republic"],
  needs=["hushing", "lysk", "maren"])
q("chain", "Where is the seat of the Republic whose consul was once the Saltwardens' warden?", [["Pell"]], ["pell"],
  ["Corran", "Lysk"], needs=["dorn", "saltwardens", "tarn", "pell"])
q("chain", "Which region holds the capital of the duchy served by the sister of the Sparrowhawk's captain?",
  [["The Brinn Flats", "Brinn Flats", "Brinn"]], ["brinn"], ["The Glassmere", "The Sable Wood"],
  needs=["cobb", "mirela", "halvard", "orvane", "corran", "brinn"])
q("chain", "What do the smelters burn in the region where Hanne Brask captains the miners?", [["peat"]], ["coppergap"],
  ["coal", "charcoal"], needs=["hanne", "coppergap", "ostrel"])

# Time: past, current, as of a date (12)
q("time", "Who ruled Maren in the year 1020 AR?", [["King Eamon Vask", "Eamon"]], ["eamon"], ["Ottilie", "Anselm"],
  needs=["maren", "eamon"])
q("time", "Who ruled Maren in the year 1050 AR?", [["Queen Ottilie Vask", "Ottilie"]], ["ottilie"], ["Eamon", "Anselm"],
  needs=["maren", "ottilie"])
q("time", "Who commanded the Orvane Light Horse before Captain Wren Sallow?", [["Captain Imre Dal", "Imre Dal", "Imre"]],
  ["dal"], ["Corin Vale", "Osric Fell"], needs=["horse", "sallow", "dal"])
q("time", "Who was spymaster to Duke Halvard before Mirela Tench?", [["Osric Fell", "Osric"]], ["osric"],
  ["Cobb Tench", "Teodric"], needs=["halvard", "mirela", "osric"])
q("time", "In which year did the Coppergap Collapse happen?", [["1049"]], ["ev_collapse"], ["1044", "1052", "1061"],
  needs=["ev_collapse", "coppergap"])
q("time", "In which year was the Sworn Charter of Wexbury sworn?", [["1020"]], ["ev_charter"], ["1017", "1024", "1031"],
  needs=["ev_charter", "wexbury"])
q("time", "Who ruled Orvane in the year 1025 AR?", [["Duke Teodric Ostrom", "Teodric"]], ["teodric"],
  ["Halvard", "Mirela"], needs=["orvane", "teodric", "halvard"])
q("time", "Which town was the League's seat in the year 1010 AR?", [["Brackford"]], ["brackford"], ["Wexbury", "Pell"],
  needs=["league", "brackford", "wexbury"])
q("time", "Who was consul of the Tarn Republic in the year 1055 AR?", [["Dorn Abel", "Dorn"]], ["dorn"],
  ["Lidia Marrow", "Ruel Dacey"], needs=["tarn", "dorn", "lidia"])
q("time", "Who was heir to Maren in the year 1030 AR?", [["Princess Ysa Vask", "Ysa"]], ["ysa"],
  ["Anselm Vask", "Ludovic"], needs=["maren", "ysa", "anselm"])
q("time", "Who was the Saltwardens' warden at Pell in the year 1046 AR?", [["Hesper Lund", "Hesper"]], ["hesper"],
  ["Ruel Dacey", "Dorn Abel"], needs=["saltwardens", "hesper", "ruel"])
q("time", "Which vessel did Cobb Tench captain in the year 1050 AR?", [["Tallow Gull"]], ["tallow_gull"],
  ["Sparrowhawk", "Morrow Gull"], needs=["cobb", "tallow_gull", "sparrowhawk"])

# Lists and counts (7)
q("list", "Name every member of the Bellwright council, leaving out its master.",
  [["Tobin Ashe", "Tobin"], ["Pim Harlow", "Pim"]], ["tobin", "pim"], ["Gerda Holm", "Sefton Gale"],
  needs=["bellwrights", "gerda", "tobin", "pim"])
q("list", "How many ships does the Tarn Navy keep, and what are they called?",
  [["two", "2"], ["Ember Crane"], ["Morrow Gull"]], ["ember_crane", "morrow_gull"], ["three", "Tallow Gull"],
  needs=["tarn_navy", "ember_crane", "morrow_gull"])
q("list", "Name the riders who serve the Light Horse under Captain Wren Sallow.",
  [["Hale Varr", "Hale"], ["Jessamy Pike", "Jessamy"]], ["hale", "jessamy"], ["Corin Vale", "Imre Dal"],
  needs=["horse", "sallow", "hale", "jessamy"])
q("list", "How many gates does Lysk have, and what are they called?",
  [["three", "3"], ["Mill Gate"], ["Brass Gate"], ["Weir Gate"]], ["mill_gate", "brass_gate", "weir_gate"],
  ["four", "Ulsgate"], needs=["lysk", "mill_gate", "brass_gate", "weir_gate"])
q("list", "Which settlements lie within the Glassmere?", [["Lysk"], ["Kettlesford"]], ["lysk", "kettlesford"],
  ["Wexbury", "Corran"], needs=["glassmere", "lysk", "kettlesford"])
q("list", "Who are the two sons of Duke Halvard Ostrom?", [["Lucan Ostrom", "Lucan"], ["Edwin Ostrom", "Edwin"]],
  ["lucan", "edwin"], ["Sefton Gale", "Cobb Tench"], needs=["halvard", "lucan", "edwin"])
q("list", "Name the two Saltwardens who sit on the Pell council.", [["Ruel Dacey", "Ruel"], ["Ninian Pardo", "Ninian"]],
  ["ruel", "ninian"], ["Lenna Quarry", "Dagny Roe"], needs=["pell_council", "saltwardens", "ruel", "ninian", "dagny"])

# Rumour or canon (5)
q("rumor", "According to rumour, who is paying the eel-weir smugglers at Kettlesford?", [["Mirela Tench", "Mirela"]],
  ["mirela"], ["Cobb Tench", "Halvard Ostrom"], needs=["kettlesford", "mirela"])
q("rumor", "What is said to lie beneath the Coppergap workings, though no miner has seen it?",
  [["Sunken Chapel", "sunken chapel", "drowned chapel"]], ["chapel_sunk"], ["Glass Crypt", "silver vault"],
  needs=["coppergap", "chapel_sunk"])
q("rumor", "According to rumour, who poisoned Duke Teodric Ostrom?", [["Osric Fell", "Osric"]], ["osric"],
  ["Mirela Tench", "Halvard Ostrom"], needs=["teodric", "osric"])
q("rumor", "According to rumour, where is the Bell of Saint Aude hidden?", [["Glass Crypt"]], ["glass_crypt"],
  ["Lysk", "Corran"], needs=["aude_bell", "glass_crypt"])
q("rumor", "According to rumour, who is secretly funding the Tarn Navy?", [["House Ambry", "Ambry"]], ["ambry"],
  ["Halvard Ostrom", "Lidia Marrow"], needs=["tarn_navy", "ambry"])

# Secrets and Audiences (7): five with secrets on, two with an Audience-only Edge
q("secret", "Who is Prince Anselm's real father?", [["Duke Halvard Ostrom", "Halvard"]], ["halvard"],
  ["Eamon Vask", "Osric Fell"], needs=["anselm", "halvard", "ottilie"], secrets=True)
q("secret", "Who really steers the Tarn council from behind the consul?", [["Ruel Dacey", "Ruel"]], ["ruel"],
  ["Dorn Abel", "Ninian Pardo"], needs=["tarn", "lidia", "ruel"], secrets=True)
q("secret", "What do the Bellwrights really use the Hushing Bell for?", [["keep the dead quiet", "silence the dead"]],
  ["hushing"], ["wolves", "thunder"], needs=["hushing", "bellwrights"], secrets=True)
q("secret", "Who is in on the fact that Consul Lidia Marrow takes money from the Saltwardens?",
  [["Ruel Dacey", "Ruel"], ["Dorian Vex", "Dorian"]], ["ruel", "dorian"], ["Dagny Roe", "Lenna Quarry"],
  needs=["lidia", "saltwardens", "ruel", "dorian"])
q("secret", "Who is in on the fact that the Sparrowhawk smuggles salt out of Pell?",
  [["Cobb Tench", "Cobb"], ["Mirela Tench", "Mirela"]], ["cobb", "mirela"], ["Halvard Ostrom", "Dagny Roe"],
  needs=["sparrowhawk", "pell", "cobb", "mirela"])
q("secret", "What really caused the Coppergap Collapse?", [["set the timbers alight", "sabotage", "sabotaged", "set it on fire", "set fire", "arson"]],
  ["ev_collapse"], ["a flood", "an accident"], needs=["ev_collapse", "coppergap"], secrets=True)
q("secret", "Who keeps the Glass Crypt?", [["Osric Fell", "Osric"]], ["osric"], ["Mirela Tench", "Teodric Ostrom"],
  needs=["glass_crypt", "osric"], secrets=True)

# Unanswerable or false premise (9)
q("unanswerable", "What is the name of the hound that guards the Glass Crypt?", [], [], ["Cerberus", "Fang"],
  needs=["glass_crypt"], answerable=False)
q("unanswerable", "In what year did Queen Ottilie marry Duke Halvard?", [], [], ["1030", "1040"],
  needs=["ottilie", "halvard"], answerable=False)
q("unanswerable", "What treasure did Cobb Tench bury in the Sable Wood?", [], [], ["gold coins", "jewels"],
  needs=["cobb", "sable"], answerable=False)
q("unanswerable", "What is the name of Prince Anselm's wife?", [], [], ["Ysa Vask", "Ludovic"], needs=["anselm"],
  answerable=False)
q("unanswerable", "Which saint founded the Tarn Republic?", [], [], ["Saint Aude", "Saint Corin"], needs=["tarn"],
  answerable=False)
q("unanswerable", "What colour is the Hushing Bell's clapper?", [], [], ["black", "green"], needs=["hushing"],
  answerable=False)
q("unanswerable", "How many cannon does the Sparrowhawk carry?", [], [], ["four", "six"], needs=["sparrowhawk"],
  answerable=False)
q("unanswerable", "Who is the Duke of Orvane's brother-in-law?", [], [], ["Cobb Tench", "Osric Fell"],
  needs=["halvard", "mirela"], answerable=False)
q("unanswerable", "Why did the Bellwright Guild move from Lysk to Corran?", [], [], ["trade", "plague"],
  needs=["bellwrights", "lysk", "corran"], answerable=False)

# Mixed membership (9)
q("membership", "Which member of the Bellwright council also couriers for the Duchy of Orvane?", [["Tobin Ashe", "Tobin"]],
  ["tobin"], ["Gerda Holm", "Pim Harlow"], needs=["bellwrights", "orvane", "pim", "tobin"])
q("membership", "Which Saltwarden also sits on the League council?", [["Lenna Quarry", "Lenna"]], ["lenna"],
  ["Ruel Dacey", "Ninian Pardo"], needs=["saltwardens", "league", "ruel", "ninian", "lenna"])
q("membership", "Which Light Horse rider was once a Saltwarden?", [["Jessamy Pike", "Jessamy"]], ["jessamy"],
  ["Hale Varr", "Wren Sallow"], needs=["horse", "hale", "jessamy", "saltwardens"])
q("membership", "Which member of the League council is also a Tarn consul?", [["Lidia Marrow", "Lidia"]], ["lidia"],
  ["Hester Wand", "Dorn Abel"], needs=["league", "tarn", "lidia", "hester"])
q("membership", "Which person who captains a Tarn Navy ship also sits on the Pell council?", [["Dagny Roe", "Dagny"]],
  ["dagny"], ["Wyn Ostler", "Ninian Pardo"],
  needs=["tarn_navy", "morrow_gull", "ember_crane", "dagny", "wyn", "pell_council"])
q("membership", "Which Tarn consul once served as a Saltwardens' warden?", [["Dorn Abel", "Dorn"]], ["dorn"],
  ["Lidia Marrow", "Ruel Dacey"], needs=["tarn", "saltwardens", "dorn", "lidia"])
q("membership", "Which Bellwright is a member of House Ambry?", [["Pim Harlow", "Pim"]], ["pim"],
  ["Tobin Ashe", "Gerda Holm"], needs=["bellwrights", "ambry", "pim", "tobin"])
q("membership", "Which captain of the Coppergap miners is also a League delegate?", [["Hanne Brask", "Hanne"]], ["hanne"],
  ["Gil Ostrey", "Hester Wand"], needs=["coppergap", "league", "hanne", "gil"])
q("membership", "Which Bellwright master also holds a seat on the Maren privy council?", [["Gerda Holm", "Gerda"]],
  ["gerda"], ["Sefton Gale", "Ottilie Vask"], needs=["bellwrights", "maren_council", "gerda", "sefton"])


def load_filler_module():
    spec = importlib.util.spec_from_file_location("filler_gen", os.path.join(HERE, "filler_gen.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def build():
    filler = load_filler_module()
    spellings = set()
    for _, _, facts, _, forbidden, _, _, _ in Q:
        for group in facts:
            spellings.update(group)
        spellings.update(forbidden)
    core_nodes = CORE_NODES
    spellings.update(n["title"] for n in core_nodes)
    spellings.update(n["key"] for n in core_nodes if len(n["key"]) > 3)
    extra = filler.filler_nodes(TOTAL - len(core_nodes), seed=700, avoid=spellings)
    facts = {
        "name": "The Quellan Basin",
        "sizeClass": 700,
        "control": False,
        "calendar": CALENDAR,
        "eras": ERAS,
        "nodes": core_nodes + extra["nodes"],
        "edges": CORE_EDGES + extra["edges"],
    }
    questions = []
    for n, (kind, text, facts_, cite, forbidden, needs, secrets, answerable) in enumerate(Q, start=1):
        item = {"id": f"q{n:03d}", "type": kind, "secrets": secrets, "question": text, "facts": facts_,
                "cite": cite}
        if needs is not None:
            item["needs"] = needs
        item["forbidden"] = forbidden
        item["answerable"] = answerable
        questions.append(item)
    with open(os.path.join(HERE, "facts.json"), "w", encoding="utf-8") as f:
        json.dump(facts, f, ensure_ascii=False, indent=2)
        f.write("\n")
    with open(os.path.join(HERE, "questions.json"), "w", encoding="utf-8") as f:
        json.dump(questions, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print("nodes", len(facts["nodes"]), "edges", len(facts["edges"]), "questions", len(questions))


if __name__ == "__main__":
    build()
