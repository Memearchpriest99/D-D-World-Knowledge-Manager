# DM World Knowledge Graph

A free, local-first tool where a Dungeon Master models campaign lore as a graph of connected entities and logs play sessions against it.

## Language

**World**:
One self-contained campaign setting, stored as a single file.
_Avoid_: Project, campaign file, vault

**Node**:
Any entity in a World, shown as an index card. Has a title, at least one Label (the default `Unsorted` when none is chosen), a one-line hook, trait bullets and DM secrets.
_Avoid_: Entity, page, note, article

**Label**:
A free-form tag on a Node (e.g. Town, Faction). Carries no rules of its own; users can create, rename and delete their own (a Label still on any Node cannot be deleted). Built-in Labels such as `Session Log`, `World`, `Unsorted`, `World Rules` and `Needs detail` are recognised by name and cannot be renamed or deleted (ADR 0003).
_Avoid_: Class, type, category

**Edge**:
A directed, named relationship from a source Node to a target Node. **Reverse direction** swaps its source and target and keeps its Predicate, Time State and Certainty; a reversed Edge stops being a Mention.
_Avoid_: Link, relation, connection

**Predicate**:
The text on an Edge describing the relationship, e.g. "secretly funds". The default on a mention-created Edge is "is mentioned".
_Avoid_: Verb, relationship type

**Mention**:
An `@Name` reference typed in a Node's text. It is a quick way to create an Edge with the default Predicate, which the user can later rename. The Edge is created only when a save newly adds the mention; a hand-deleted Edge stays deleted until the mention is added again (ADR 0005).
_Avoid_: Tag, backlink

**Time State**:
Whether an Edge is true of the world now (`current`) or only used to be (`past`).
_Avoid_: Status, lifecycle

**Certainty**:
Whether an Edge is established lore (`canon`) or unconfirmed (`rumor`). Independent of Time State.
_Avoid_: Status, confidence

**DM Secret** (to become **Secret**, ADR 0034 as amended: a fact that only some in the World know and are hiding. Little known: some know it and do not hide it. Unknown: nobody in the World knows it):
Hidden truth or plot hook on a Node, kept apart from the Node's public traits. A Node may hold several, each with its own **Known by** list; an empty list means nobody in the World knows it, only the DM. A mention in a DM Secret makes a secret link.
_Avoid_: Spoiler, private note

**Secret Node** (ADR 0034):
A Node that is secret as a whole, such as a cult nobody knows exists, marked by the built-in Label `Secret`. It has its own Known by list, read as a DM Secret's is. Not the same as a public Node that holds a DM Secret.
_Avoid_: Hidden node, private node

**Known by**:
The Audiences (Nodes) on a DM Secret, a Secret Node or a secret link. Unlike an Edge's Audiences, an empty list means nobody, not everyone. Knowing a secret does not mean knowing who else knows it.

**Secret link**:
An Edge made by an `@` mention in a DM Secret (ADR 0034). It is known by the Known by list of that secret, so nobody knows it while nobody knows the secret.

**Session Log**:
A Node recording what happened in one play session, whose bullets can propose changes to canon.
_Avoid_: Recap, journal entry

**Containment Edge**:
An Edge flagged as hierarchy: its source Node is located in or part of its target, the container (ADR 0018). Used to group Nodes under a parent hub when zoomed out. Only a current, canon Containment Edge is structural: it places Nodes and takes part in the loop rule. A past or rumored one is drawn as a ghosted link and places nothing (ADRs 0015, 0016).
_Avoid_: Parent link, hierarchy edge

**Guide** (planned, ADR 0032; the earlier **Onboarding Modes** were removed by ADR 0037, and their text is in `docs/guides/`):
A packaged task the DM starts in the World Agent, such as Top-Down, Bottom-Up, Conversational, or an interview about one Node. It sets the agent's instructions, its stages and which actions it may use. The DM can start one any time, optionally on a Node.
_Avoid_: Skill (a character's skill in play), mode, onboarding mode, playbook, wizard, template

**Onboarding Summary**:
A short note of what an onboarding established and which Nodes it created, kept in the World file. No new ones are made since onboarding was removed (ADR 0037); saved ones can be read or deleted for good in Settings (ADR 0023). Guides are planned to offer one again (ADR 0032).
_Avoid_: Transcript, onboarding log

**World Agent** (planned, ADRs 0032, 0035 and 0036; today the read-only **Lore Assistant**):
The panel beside the canvas where the DM talks to the AI about their World in plain language, both to ask and to build, and where Guides run. It replaces the Lore Assistant. Answers come only from the Nodes retrieved for the message and cite them; when nothing relevant is found it says "I don't have that in your world". Changes it wants to make arrive as Proposals. Its conversations are saved in the World file as the Chat history, which the DM can reopen or delete; deleting is final (ADR 0023).
_Avoid_: Lore Assistant (the old, read-only name), chatbot, AI chat, copilot

**Proposal**:
A Node or Edge suggested by the AI or by Session Log processing that is not part of the World until the DM accepts it.
_Avoid_: Suggestion, draft

**Auto-accept** (planned, ADR 0032):
A switch the DM turns on for one World Agent chat or one MCP connection, so its Proposals are accepted as soon as they are made. Off by default; turning it on warns the DM.
_Avoid_: Trusted mode, direct edits

**Ask** (planned, ADRs 0032 and 0036):
A World Agent action that asks the DM one question with two to four options, to settle what a message means. The options are numbered in the chat; the DM types a number or answers in their own words (ADR 0036). It changes nothing.
_Avoid_: Prompt, clarification

**Reading step** (planned, ADR 0036):
The World Agent's first look at a message, before it finds the lore: it restates the question so it stands alone and works out whether it asks what someone knows, and who.
_Avoid_: Intent detection, classification

**Compaction** (planned, ADR 0036):
Replacing the older part of a long chat with a short summary, in what the model is sent. The saved chat keeps every message.
_Avoid_: Trimming, truncation

**Stub**:
A Node with a title but no hook, traits or DM Secrets yet, often created on the fly via `@`. Labels do not change this.
_Avoid_: Placeholder, draft node

**Needs detail** (ADR 0030):
A built-in Label marking a Node as provisional, such as a decision the DM has not made yet. Unlike a Stub, the Node may already have full content. The Nodes carrying it are listed beside the Stubs, and removing the Label closes the item. A World Rule marked this way is shown as provisional to the model, and a lore answer that rests on such a Node says so.
_Avoid_: TODO, draft

**Lore benchmark** (ADR 0033):
The developer's measurement of how well the local models answer from, and build in, invented test Worlds. It is not part of the app.
_Avoid_: Benchmark on its own (the app's GPU speed measurement), eval

**Tier**:
A named height band (e.g. Planet, Continent, City) that groups Labels and orders Nodes from highest to lowest in tree mode.
_Avoid_: Level, layer, rank

**Model Tier**:
A pair of local models (one generation model and the shared embedding model) that fits a GPU's VRAM budget, chosen by the app per ADR 0010. The UI calls it by its label, as in "Small model".
_Avoid_: Tier on its own (that is the height band), model size

**Graph Mode / Tree Mode**:
The two ways the canvas shows a World: as a web of Edges around a focus Node, or as containment sorted into Tier bands.
_Avoid_: View type, layout

**Checkpoint**:
An automatic, point-in-time copy of a World that the DM can restore, described by when it was taken and how many changes it holds.
_Avoid_: Backup, snapshot, save point

**Proposal (session)**:
A reviewable suggestion derived from a Session Log's mentions (a new Edge, ending current Edges, or a Historical Event) that changes nothing until the DM accepts it.
_Avoid_: Auto-update, suggestion

**World Rules** (ADR 0027):
Nodes carrying the built-in Label `World Rules`, whose public hook and traits are pinned at the start of every AI prompt within a token budget (the rules left out are named to the DM). Prose for the DM and the model; the engine does not enforce them.
_Avoid_: Constraints, validation

**Audience** (ADR 0028):
A Node (a Faction, a Person, a place) that knows a given Edge. An Edge with no Audience is known to everyone. The DM always sees everything.
_Avoid_: Viewer, permission

**Calendar** (ADR 0026, built):
A World's optional system for in-world dates: months with names and lengths in days, days per week, one optional leap rule, the World's present date, and dated renames of months and weekdays. Without a Calendar, a World has no dates.
_Avoid_: Date system, timeline (that is the canvas mode, ADR 0031)

**Era** (ADR 0026, built):
A named span of a World's history that starts at a date and ends where the next Era starts. Every date is in exactly one Era. An Era may be secret: its name and span show, but what happened in it is a DM Secret.
_Avoid_: Age, period (a Period is a Node)

**Epoch** (ADR 0026; built: a boundary with before and after labels and a year-zero setting):
An Era boundary that years count from, with a before and an after label such as BE1 and AE1. An Era between two Epochs can be written in either notation.
_Avoid_: Anchor, origin, reference event

**Event** (built, ADR 0026):
A built-in Label for a Node that happened on one day. It can carry an in-world date and can repeat yearly.
_Avoid_: Historical Event (a Node made from a session Proposal, with its own Label)

**Period** (built, ADR 0026):
A built-in Label for a Node that lasted longer than a day, with a start and an optional end (open end means ongoing). It need not match any Era and can repeat yearly.
_Avoid_: Era (an Era partitions the whole timeline; a Period is ordinary lore), duration

**Timeline** (built, ADR 0031):
The third canvas mode, a horizontal axis of Eras, Epochs, Events and Periods. Not to be confused with Time State.
_Avoid_: Chronology view

**View as** (ADR 0028):
A canvas picker that shows the World as known to one chosen Audience; the DM can hide or ghost what that Audience does not know.
_Avoid_: Player view, impersonate

**Map** (planned, ADR 0029):
A reference image belonging to a Node, with Nodes pinned at positions on it.
_Avoid_: Battlemap, canvas
