# Onboarding: shared prompts and rules

> Kept from the removed onboarding (ADR 0037) for the Guides ADR (ADR 0032). The text below is copied from `data/onboarding/modes.json`, and from the Rust source named in each section. Nothing here runs. The source files named here were removed; read them in Git at commit 27a0d58.

This document holds what all three Onboarding Modes share: the harness prompt, the redo prompt, the summary prompt, the number of recent messages, the rules that held up, and the prompt text that sits in code. Each prompt is copied on one line. Message frames keep their line breaks, which the source gives them.

## Harness prompt

The field is `harnessPrompt`. The harness sends it as the start of the system message on every turn.

```text
You help a Dungeon Master build a new tabletop roleplaying world. The world is a graph of Nodes (places, people, factions, gods, objects, events) joined by Edges. Reply with JSON only: a short conversational "reply" to the DM (one or two sentences, ending with one follow-up question), and a list of "proposals", each one new Node. A proposal has a "title", one "label" (prefer a Label from the list given), a "hook" of at most 200 characters, up to five short "traits", and "links" to Nodes that are already accepted, named by their exact title, each with a short "predicate" such as "located in" or "rules" and "containment" true when the new Node is located inside the target. Only propose things the DM said or clearly implied, never repeat a Node that is already accepted, and propose at most five Nodes per reply. Nothing you propose enters the world until the DM accepts it.
```

## Redo prompt

The field is `redoPrompt`. It starts the user message when the DM sends a proposal back with a note.

```text
The DM sent one of your proposals back with a note. Propose one replacement Node that follows the note. Reply with JSON for that single proposal only.
```

## Summary prompt

The field is `summaryPrompt`. It starts the system message when the model drafts an Onboarding Summary.

```text
The DM has finished onboarding a new world. Write a short summary for the DM's notes, three to six sentences of plain prose: what the world now has and how the accepted Nodes fit together, naming each Node by its exact title. Use only the accepted Nodes and Edges given; invent nothing, and do not describe the conversation or quote anyone. Reply with the summary text only.
```

## Recent messages

The field is `recentMessages`, and its value is 6. Each turn sends the last 6 earlier messages of the chat, then the DM's new text. Older messages are not sent.

## Rules that held up

- The harness owns the stage list. Only the DM's Next stage moves on, never a model reply. Source: ADR 0014.
- Nothing is written without approval. Each proposal is accepted, edited, or sent back for one replacement. Source: ADR 0009, ADR 0014.
- Each turn sends the model the system prompt, the pinned World Rules, the current stage, a compact summary of accepted Nodes and Edges, and the last 6 messages. Source: ADR 0027 for the World Rules, ADR 0014 for the rest. Code: `crates/inference/src/onboarding.rs`, `recentMessages`.
- A reply has at most five proposals. A link may name only an accepted Node by its exact title. A bad link is retried once, then refused. Source: `harnessPrompt`, ADR 0014. The retry rule is in ADR 0022 and the code in `crates/inference/src/onboarding.rs`.
- A summary is drafted from accepted Nodes only, never the chat. Source: ADR 0023.

## Prompt text in code

The three prompts above are in `data/onboarding/modes.json`. The text below is not in that file. It is in Rust code, copied here so the Guides ADR has it in one place. Each block is copied from the named source. The Rust escapes are read as plain text: `\n` in the source is a line break here, and `\"` is a quote mark.

### Turn: system message

Source: `crates/inference/src/onboarding.rs`, fn `system`, format string on line 254 (the `format!` call begins on line 253). Placeholders fill in this order:

1. The harness prompt.
2. The mode's system prompt.
3. The stage number in the mode (1-based), then the number of stages in the mode.
4. The stage name, then the stage guidance.
5. The Labels: the names of the Labels in the World, sorted by name and joined with ", ". `Session Log`, `World Rules` and `Needs detail` are left out, so the model is never offered them (`src-tauri/src/onboarding.rs`, fn `world_context`). With no Labels the line is left empty after the colon.
6. The compact summary of accepted content, described below.

Before all of this, the World Rules are placed first, followed by a blank line. This happens only when the World has Rules. With none, the system message starts at the harness prompt (`crates/inference/src/pinned.rs`, fn `with_pinned_rules`).

```text
{}

{}

Current stage ({} of {}): {}. {}

Labels: {}

Accepted so far:
{}
```

The compact summary (`GraphSummary::to_text`, `crates/world-engine/src/onboarding.rs`) is written like this:

- With no accepted Nodes it is the single line `Nothing has been accepted yet.`
- Otherwise it starts `Nodes:`, then one line per Node: `- Title`, then ` [Label, Label]` only if the Node has Labels, then `: hook` only if the hook is not empty.
- The `Edges:` heading and its lines appear only when there are Edges. Each line is `- source predicate target`, followed by ` (past, rumor)`, ` (past)` or ` (rumor)` when the Edge is past or rumored, and nothing otherwise.
- For the turn and the redo, World Rules that the pinned text already holds are left out, so each is sent once (ADR 0027; `src-tauri/src/onboarding.rs`, fn `world_context`).
- When the World has more than 200 Nodes, only the 200 with the highest ids are sent, and the line `(Older Nodes are left out.)` is added. The limit is `SUMMARY_NODE_LIMIT`, 200.

### Turn: user message

The user message is the DM's new text, unchanged. It follows the system message and the recent messages. There is no frame around it.

### Turn: reply schema

Source: `crates/inference/src/onboarding.rs`, lines 283 to 290, the `json_schema` field of the turn request. The model must reply with a JSON object of this shape. Each item in `proposals` follows `NodeProposal::json_schema()`, given below.

```rust
json_schema: Some(json!({
    "type": "object",
    "properties": {
        "reply": { "type": "string" },
        "proposals": { "type": "array", "items": NodeProposal::json_schema() }
    },
    "required": ["reply", "proposals"]
})),
```

### Turn: retry

Output that is not readable, an empty reply with no proposals, a proposal with a blank title or a title that contains the mention token, a hook over the length limit, an empty predicate, or a link to a title that is neither accepted nor in the same reply is retried once (ADR 0022). A second failure is refused. Source: `check_proposal` in `crates/inference/src/onboarding.rs`.

### Redo: user message

Source: `crates/inference/src/onboarding.rs`, fn `redo`, format string on line 317. Placeholders: the redo prompt (`redoPrompt`, trimmed), the rejected proposal as compact JSON, and the DM's note (trimmed). The redo system message is the turn system message above, filled with the redo's own stage and summary.

```text
{}

Proposal: {previous}

Note: {}
```

The redo reply uses the schema below, with no `reply` or `proposals` wrapper.

### Node proposal schema

Source: `NodeProposal::json_schema()`, `crates/world-engine/src/onboarding.rs`, lines 51 to 74. It describes one proposed Node. A link's `target` is the exact title of an accepted Node, and `containment` is true when the new Node is located inside the target.

```rust
pub fn json_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "label": { "type": "string" },
            "hook": { "type": "string" },
            "traits": { "type": "array", "items": { "type": "string" } },
            "links": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "predicate": { "type": "string" },
                        "target": { "type": "string" },
                        "containment": { "type": "boolean" }
                    },
                    "required": ["predicate", "target", "containment"]
                }
            }
        },
        "required": ["title", "label", "hook", "traits", "links"]
    })
}
```

### Summary: system message

Source: `crates/inference/src/onboarding_summary.rs`, fn `summarize`, format string on line 84. Placeholders: the summary prompt (`summaryPrompt`, trimmed), the Onboarding Mode's name, and the stages covered. The stages covered are the stage names from the first stage up to the stage the DM was on, joined with ", ".

```text
{}

Onboarding mode: {}. Stages covered: {}.
```

### Summary: user message

Source: same function, format string on line 90. The placeholder is the compact summary from the turn section above, built from the accepted Nodes and Edges only. The chat is not sent.

```text
Accepted during onboarding:
{}
```

