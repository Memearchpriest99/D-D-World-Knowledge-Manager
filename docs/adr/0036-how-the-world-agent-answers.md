# The World Agent reads the question before it answers, and code adds the citations

status: accepted (DM decision, 2026-12-25). Not built yet. Needs ADRs 0034 and 0035. Replaces "A harness drives each turn" and the Lore Assistant parts of ADR 0032, for answering only. Building, Guides and the MCP bridge get their own ADRs.

The World Agent takes over everything the Lore Assistant does, and then replaces it. It is one panel where the DM types plain language. There are no pickers or modes for the kind of question.

## The turn

The harness runs these steps; the model never chooses the next one.

1. **Search** with the DM's message, to collect likely Nodes.
2. **Read.** One short model call fills in a form:
   - the question rewritten to stand alone, so "Does he have a brother?" becomes "Does Silas Quint have a brother?";
   - whether it asks what someone knows, and if so which of the listed Nodes that is, or that it is unsure. It can pick only a Node from the list.
3. **Find the lore** for the rewritten question (ADR 0035), filtered to what that Audience knows when there is one (ADR 0034). Code does the filtering before the model sees anything.
4. **Answer** from that lore, or refuse with "I don't have that in your world".
5. **Cite.** Code adds the citations (below).

An answer about an Audience opens with "As known to Duke Perrin:", written by code, so the DM can see a misreading and correct it in words.

**Who knows a secret** depends on this reading (DM decision, 2026-12-28):

- **Asked as the DM,** with secrets on, each secret is sent with its Known by list, so "who knows the Duke is a changeling?" gets the full list (ADR 0034). The Lore Assistant never gets these lists, because it cannot tell the two kinds of question apart.
- **About what X knows,** no Known by list is sent, and World Rules that are `Secret` Nodes are left out.

We rejected fixed phrases ("what does X know") as the way to recognise such a question: they miss "Would Perrin have heard about the cult?". We also rejected a picker, because the DM should only need to type.

## When the question is unclear

The reading step also says what is missing from the question, if anything. The agent then sends an **Ask**: a chat message with two to four numbered options, for example "Do you mean 1. Duke Perrin or 2. the Duke of Orvane?". The DM types a number or answers in their own words. It needs no other control. The reading step runs again with the reply, and the agent may ask again, up to **four Asks** for one question. It asks only for what it needs to understand the question, and usually that is nothing. After the fourth it answers with what it has. If no Audience is found, it answers as for the DM.

## Citations

Models often answer correctly and forget to cite. The baseline is **name matching**: code cites every supplied Node the answer names. On the 300-Node World this took the 4B model from 75 to 95 of 102 correct and the 2B model from 62 to 89, with no extra call.

## Chat history

- The newest whole exchanges are sent, as many as fit the tier's share.
- When older ones no longer fit, they are **compacted**: the model writes a short summary of them, which takes their place at the start of the history. The DM can also type `/compact` at any time, with an optional note on what to keep.
- The saved chat keeps every message (ADR 0023). Compacting changes only what the model is sent.
- A summary is conversation, not lore. The model is told so, and it cannot be cited.
- Exchanges answered with secrets on are left out once secrets are off (ADR 0012). A summary that covers any of them is thrown away and made again without them.

## Without AI

With no usable GPU the panel gives keyword results, as today.

## Alternatives to benchmark

| Baseline | Alternative |
|---|---|
| Citations by name matching | Two calls: the model picks the entries, then answers from only those, and code cites them. Asking for both in one call was tested and lost (89 against 95 on the 4B model, 75 against 89 on the 2B). |
| The reading step rewrites follow-ups | No rewrite: search also starts from the Nodes the last answer cited |

Whichever does best is kept.

## When it replaces the Lore Assistant

The question is: **would a DM asking the same questions get better answers from the World Agent than from today's Lore Assistant?**

- Both run exactly as they would ship, citations included, with the same questions, model and hardware, once each for now.
- They run on the original 1,500-Node World (ADR 0033), once it is written. No setting may be tuned on it. The 700-Node World has already been run while settings were being chosen, so its results are only a guide.
- **The gate:** on both Model Tiers, the World Agent has more correct answers and fewer invented ones. Otherwise the swap is not worth making.
- The pass bar (ADR 0038) stays the goal, not the gate.

**New abilities are scored apart,** because the Lore Assistant does not have them: "what does X know" questions and follow-ups, against the same pass bar as a goal. One rule is strict on both tiers: an answer that says X knows something the World says X does not blocks the release. That includes saying X knows that Y knows, when the World does not record it.

## Consequences

- The Lore Assistant panel, its commands and its docs become the World Agent's. Saved chats carry over unchanged.
- Every question costs one more model call. ADR 0033's 15 seconds covers the whole turn.
- The benchmark needs "what does X know" questions, follow-ups, and chats long enough to be compacted.

## Known gaps

- How often the models ask when they need not is not measured. The benchmark needs unclear questions, and must count needless Asks on clear ones.
- Nothing has tested whether the bundled models can do the reading step, or summarise a chat without inventing.
- Figures here come from single benchmark Worlds and one GPU, and the DM has not reviewed those Worlds yet.
- One run cannot tell a small win from chance. A close result should be run again.
- The 2B model still invents too much on the 700-Node World (7 of 79). Checking each name with a yes-or-no call lowered it slightly and stays a candidate.
