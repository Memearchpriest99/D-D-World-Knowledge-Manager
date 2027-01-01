# The local models are measured on invented Worlds, with deterministic scoring

status: accepted. Not built yet. Replaces the Benchmark section of ADR 0032. Its pass bar was changed by ADR 0038.

What the World Agent can do depends on what the bundled local models can do, so that is measured before the rest is designed. The benchmark is a planning instrument and a quality bar, not a hard release gate. It runs only on a real GPU and only when opted in (like `DM_AI_REAL`), never in CI, and never two runs at once.

## Worlds

Three original Worlds of about 300, 700 and 1,500 Nodes, which no model has seen, and a control: the 300-Node World padded to 1,500, asked the same questions, to separate size from difficulty. No copyrighted setting, and never a real user's World. A World used as training data stops counting as a benchmark.

## Questions

Counts per World. Every World has the same mix, except that the 300-Node World has five more secret questions (DM, 2027-01-01): they ask what is a secret and who knows it (ADR 0034).

| Type | 300 | 700 | 1,500 |
|---|---|---|---|
| Direct fact from one Node | 3 | 7 | 15 |
| One relationship | 4 | 9 | 20 |
| Chain of two or more relationships | 6 | 14 | 30 |
| Time: past, current, "as of" a date | 5 | 12 | 25 |
| Lists and counts | 3 | 7 | 15 |
| Rumor or canon | 2 | 5 | 10 |
| Secrets and Audiences | 8 | 7 | 15 |
| Unanswerable or false premise | 4 | 9 | 20 |
| Mixed membership | 4 | 9 | 20 |
| **Total** | **39** | **79** | **170** |

**Mixed membership** asks about one group whose members also belong to another, such as members of a guild who also serve a kingdom. The model must not treat membership in one as membership in the other.

Rules for writing them:

- No yes/no questions.
- A question never contains its own answer. A script checks this, and checks every answer against the World's facts.
- A separate agent, which did not write the questions, reviews each one: it has exactly one right answer, that answer follows from the World's facts, it cannot be guessed without them, and its wrong values cover the likely mistakes.
- On the 300-Node World a question needs at most 6 Nodes to answer. The 700 and 1,500-Node Worlds have no such limit: a complex World has answers that draw on many more, and their questions should include some that do.

## Modes

| Mode | What the model gets |
|---|---|
| Search only | No model. It checks what retrieval finds. |
| Facts supplied | The needed Nodes plus other Nodes as distractors |
| Full | What today's retrieval finds |

On the 300-Node World both model modes give at most 6 Nodes, as the Lore Assistant does today. On the larger Worlds that limit does not apply: Facts supplied gives every needed Node, and Full (and so Search only) takes as many Nodes, best match first, as fit in the context.

The context in both model modes is today's Lore Assistant format with in-world dates (ADR 0026) and Audiences (ADR 0028) added. The benchmark reads them from the engine; the app does not change.

The current Lore Assistant, unchanged, also runs once on the questions. It is a side comparison, to see how its answers differ, and does not count towards the pass bar.

There is no mode without lore. The Worlds are invented, so it could only catch guessable questions, which the writing rules and the review catch.

## Scoring

No model judges an answer: a local one is too weak to grade a local model, and a hosted one in the product's test loop is not wanted. The scorer takes the answer text, the cited Node ids and whether the model refused, so any prompt format can plug in.

- **Correct:** every required fact appears, in one of its accepted spellings, and the required Nodes are cited. An unanswerable or false-premise question is correct only when the model refuses. Correcting the premise and answering instead counts as wrong: the model never bends a question to fit.
- **Invented:** an unanswerable question gets an answer, a listed wrong value appears, or a name or number appears that was not given to the model.
- **Secret leak:** removed (known-by ticket 03, ADR 0034), because nothing is hidden from the DM. The strict rule of ADR 0036 takes its place.
- **Search only:** a question passes when every required Node is retrieved. The run also reports whether each required fact reached the context.

A made-up relationship between two real names goes unseen unless it is a listed wrong value. A sample of passed answers is checked by hand once per baseline to measure how much slips through.

## Building tasks

About 30 tasks on the 300-Node World, and on the 1,500-Node World for the final exam (ADR 0038), scored separately from the questions. A task is checked on the reply's actions: their types and endpoints, that existing Nodes are reused, and that nothing extra is proposed. An unclear request passes only with an Ask that contains the expected options.

Building tasks run like the questions: in the Facts supplied and Full modes, through the temperature sweep below. They are judged on their own, on the Full mode, against the same 80% correct and 5% invented.

## Multi-step building tasks

Added 2026-12-25, to see whether a model does better over several messages than in one shot. They are tasks of their own: the single-message tasks above do not change, so their scores stay comparable. There are two kinds.

| Kind | How it goes | What it tests |
|---|---|---|
| Model asks | The request leaves something out. The model may ask up to 3 questions, one a turn, then proposes changes. | Whether it asks for what is missing instead of inventing it |
| DM follows up | The DM sends 2 to 4 messages, the later ones adding to or correcting the earlier ones. | Whether it keeps track, and changes only what the DM asked |

- **One proposal.** Nothing is approved between turns. Every reply gives the whole list of changes wanted so far, and only the last reply's list is scored, against the final set of changes. An earlier reply's mistake that the model then drops costs nothing.
- **The DM is a script**, so runs repeat and no model plays the DM. A "Model asks" task lists what the DM knows, each answer with the words that show a question is about it. A question gets every answer it matches, or "No preference." when it matches none. A match is by words, so the unanswered questions of the first baseline are checked by hand.
- A reply with no question ends a "Model asks" task, and its changes are scored. A fourth question ends it too, as a failure.
- The model is shown the conversation so far with each message. Full mode retrieves on all of the DM's messages together.
- **Scoring** is that of the single-message tasks, with the same 80% correct and 5% invented. A value only the DM's script holds counts as invented when the model uses it without having been told. The number of questions asked is reported too.
- **Time:** each turn has the 45 seconds of a building turn.
- **Settled while building it:** a question is an Ask among the reply's changes (the first one); a question in the reply's sentences does not count. In a "DM follows up" task a question gets no answer: the DM's next message is sent as written. A turn that fails or times out ends the task as a failed reply. Each kind has its own temperature choice, as questions and building tasks have.
- Each World has 10 tasks of each kind, on the 300-Node World and on a held-out copy of the 700-Node one that nothing is tuned on. Both kinds are reported separately from each other and from the single-message tasks. A separate agent reviews them, as it does the questions.
- **`--aids running-list`** (opt-in, one of the aids): from the second message on, the model is shown the changes held so far, numbered, and replies only with the changes to add and the numbers to remove. Code keeps the list across turns and that list is scored. Identical re-adds are kept once. The other aids act on the added steps only; Resolve still names the whole list, so under it the list only grows.

## Pass bar

Judged per model, on the Full mode, over all 288 questions of the three Worlds together (the control is reported beside them):

- a DM_Score (ADR 0038) of at least 0.85,
- at most 10% invented.

This replaces the first bar of 80% correct and 5% invented, here and wherever this ADR still names it.

Each World and question type is also reported, and a World under 70% correct is flagged. A single World's questions are too few to pass or fail on alone. The report also gives the Search only and Facts supplied scores, each on its own, so a failure can be traced to retrieval or to the model.

On the DM's RTX 5060 Laptop with the 4B model, 95% of answers finish within 15 seconds and 95% of building turns within 45 seconds, timed to the complete reply with the model already loaded. These are starting bars, to be tightened later.

## Temperature

On the 300-Node World, the Facts supplied and Full modes run once at temperature 0 and three times each at 0.3 and 0.6, for both local models, on the questions and on the building tasks. For each model, the temperature with the most correct answers that also meets the invented limit is chosen, separately for questions and for building tasks. The one for questions is used on the larger Worlds, with one run each.

## Reference models

Claude Sonnet and Claude Haiku answer the Facts supplied mode once each, to show whether a question is fair and how far the local models are behind. The runner writes the prompts to a file, a Claude Code subagent answers them and the runner scores the replies, so the repository gains no network code or API key (ADR 0006). Their temperature cannot be set, and Claude Code adds its own system prompt, so they are a rough ceiling. Hosted models see only the invented Worlds.

## File format

One tracked folder per World, holding `facts.json` and `questions.json`. The `.world` file is generated from them through the engine. Questions name Nodes by a short key, not the database id.

```json
{ "id": "q017", "type": "time", "secrets": false,
  "question": "Who ruled Vare in year 500?",
  "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"],
  "forbidden": ["Aldric"], "answerable": true }
```

`facts` lists the required facts, each as its accepted spellings. A building task has `expect` (the actions, or an Ask with its options) in place of `facts` and `forbidden`.

A question of type `secret` with `"secrets": false` is skipped and counted; every other question is asked with secrets.

A question may also carry `needs`: the keys of the Nodes needed to answer it, which default to `cite`. `facts.json` states `sizeClass` (300, 700 or 1500) and `control` (whether the World is the control). A Node's `secretList` gives each secret its `text` and the `knownBy` keys of the Nodes that know it (ADR 0034); a key no Node has is a problem in `check`. Known by is described in `docs/ai/benchmark-worlds.md`.
