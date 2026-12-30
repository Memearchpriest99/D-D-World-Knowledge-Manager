# The World Agent reads named Nodes, then matches, then their neighbours, within a budget set by its Model Tier

status: accepted (DM decision, 2026-12-25). Not built yet. Needs ADR 0034. Replaces the retrieval and context parts of ADR 0032.

This decides which lore reaches the model on each turn, how that lore is written, and how the context is divided. How the agent answers from it is ADR 0036.

## Why

Today's Lore Assistant searches by meaning only and reads at most 6 Nodes. On the 300-Node benchmark World (ADR 0033) that found every Node needed for 11 of 34 questions, and the 4B model answered 53% correctly, against 79% when it was handed the right lore. Starting from named Nodes and following Edges found them for 31 of 34, and for 33 with the relevance cutoff off.

## How lore is found

Nodes are taken in this order until the lore share of the context is full:

1. **Named:** Nodes whose title appears in the question, as whole words.
2. **Matches:** Nodes found by meaning, best first.
3. **One step:** Nodes one Edge away from those.
4. **Two steps:** Nodes two Edges away.

Pinned World Rules (ADR 0027) and the timeline summary (ADR 0031) are always sent, and a rule is not sent twice. Secrets are part of the lore like anything else (ADR 0034, amended 2026-12-30). Only a question about what X knows is filtered, before any of this reaches the model, and then an Edge that X does not know is not followed in steps 3 and 4.

## How an entry is written

As the Lore Assistant writes it, with two additions, in the benchmark's format:

- **Dates** on Nodes and Edges: `(past, since 820 AC)`.
- **Who knows it**, on Edges and secrets, and whether it is being hidden: `(known only to The Ashen Hand [41])`. They are left out of a question about what X knows, because X does not know who else knows (ADR 0034).

No "as of" filter is applied to a question about a date. The dates are shown and the model works it out. If time questions stay weak in the benchmark, the existing "as of" filter (ADR 0031) is the next step.

## No limit on Edges

The Lore Assistant shows a Node's 12 oldest Edges and does not say that it cut any, so a list could be presented as complete when it is not. That limit goes. An Edge takes about 16 tokens, so even the busiest Node in the current benchmark Worlds, with 20 Edges, takes about 320.

The context is still a ceiling. When the lore does not fit:

- Whole Nodes are dropped from the end of the order: two steps first, then one step, then matches. Named Nodes go last.
- Edges are cut only when a named Node is too large by itself. The entry then ends "and N more not shown", so the answer can say it is incomplete.

Whether a limit is needed is a question for the benchmark. The 1,500-Node World must hold a Node with about 100 Edges, because no World has one today.

## Settings belong to the Model Tier

No code names a model. Each Model Tier's row in `data/ai/model-tiers.json` (ADR 0010) holds the settings, beside the World Rules share it already has:

| Setting | Large | Small |
|---|---|---|
| Context length | 4,096 | 4,096 |
| Whole prompt, without the reply | 3,584 | 2,560 |
| World Rules | 512 | 384 |
| Timeline summary | 192 | 192 |
| Chat history | 400 | 250 |
| Reply | 512 | 512 |
| Relevance cutoff | none | 0.5 |
| Temperature | 0 | 0 |

- The shares are maximums. Lore takes everything the others leave, including what they do not use.
- **The cutoff** is the score below which a match is ignored. Without one the 4B model still refused all 9 unanswerable questions on the 700-Node World. The 2B model invents more as its prompt grows (27 of 102 replies without the cutoff or the smaller prompt, 20 of 102 with them), so its tier keeps both.
- The chat history shares are estimates. The other values are the best measured so far, mostly on one World.
- **A new model joins a tier only after a benchmark run with that tier's settings.** If it does better with others, the row changes, not the code.

## Known gaps

- The effect of a longer context is not measured. The 4B model may reach about 14,000 tokens on the DM's card with a compressed cache, by calculation only.
- Tokens are estimated, not counted with the model's tokenizer (ADR 0027).
- Pending Proposals need a share too. The ADR on building sets it.
- A title is matched as written. "Perrin" alone does not name "Duke Perrin"; the search by meaning and the reading step (ADR 0036) have to cover that.
