# DM World Knowledge Graph

A free, local-first tool where a Dungeon Master models campaign lore as a graph of connected entities and logs play sessions against it.

## Language

**World**:
One self-contained campaign setting, stored as a single file.
_Avoid_: Project, campaign file, vault

**Node**:
Any entity in a World, shown as an index card. Has a title, one or more Labels, a one-line hook, trait bullets and DM secrets.
_Avoid_: Entity, page, note, article

**Label**:
A free-form tag on a Node (e.g. Town, Faction). Carries no rules of its own; users can create their own. Built-in Labels such as `Session Log` are recognised by name (ADR 0003).
_Avoid_: Class, type, category

**Edge**:
A directed, named relationship from a source Node to a target Node.
_Avoid_: Link, relation, connection

**Predicate**:
The text on an Edge describing the relationship, e.g. "secretly funds". The default on a mention-created Edge is "is mentioned".
_Avoid_: Verb, relationship type

**Mention**:
An `@Name` reference typed in a Node's text. It is a quick way to create an Edge with the default Predicate, which the user can later rename.
_Avoid_: Tag, backlink

**Time State**:
Whether an Edge is true of the world now (`current`) or only used to be (`past`).
_Avoid_: Status, lifecycle

**Certainty**:
Whether an Edge is established lore (`canon`) or unconfirmed (`rumor`). Independent of Time State.
_Avoid_: Status, confidence

**DM Secret**:
Hidden truth or plot hook on a Node, kept apart from the Node's public traits.
_Avoid_: Spoiler, private note

**Session Log**:
A Node recording what happened in one play session, whose bullets can propose changes to canon.
_Avoid_: Recap, journal entry

**Containment Edge**:
An Edge flagged as hierarchy: its source Node is located in or part of its target, the container (ADR 0018). Used to group Nodes under a parent hub when zoomed out.
_Avoid_: Parent link, hierarchy edge

**Onboarding Mode**:
One of three AI-guided ways to seed a new World: Top-Down, Bottom-Up or Conversational.
_Avoid_: Wizard, template

**Onboarding Summary**:
A short note of what an onboarding established and which Nodes it created, kept in the World file in place of the onboarding chat, which is never saved. The model drafts it from the accepted Nodes, or the DM writes it without AI; it is saved only when the DM saves it, and can be read or deleted for good later (ADR 0023).
_Avoid_: Transcript, onboarding log

**Lore Assistant**:
The panel where the DM asks questions about their World in plain language. Answers come only from the Nodes retrieved for the question and cite them; when nothing relevant is found it says "I don't have that in your world". Its conversations are saved in the World file as the Chat history, which the DM can reopen or delete; deleting is final (ADR 0023).
_Avoid_: Chatbot, AI chat

**Proposal**:
A Node or Edge suggested by the AI or by Session Log processing that is not part of the World until the DM accepts it.
_Avoid_: Suggestion, draft

**Stub**:
A Node with a title but no hook, traits or DM Secrets yet, often created on the fly via `@`. Labels do not change this.
_Avoid_: Placeholder, draft node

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
