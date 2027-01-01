# The World Agent reads the question before it answers, and code adds the citations

status: accepted (DM decision, 2026-12-25). Not built yet. Needs ADRs 0034 and 0035. Replaces "A harness drives each turn" and the Lore Assistant parts of ADR 0032, for answering only. Building (ADR 0039), Guides and the MCP bridge get their own ADRs. Amended 2026-12-30 after a design review: chat history, a person who cannot be identified, and secrets.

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

- **Asked as the DM,** each secret is sent with its Known by list, so "who knows the Duke is a changeling?" gets the full list (ADR 0034). The Lore Assistant never gets these lists, because it cannot tell the two kinds of question apart.
- **About what X knows,** no Known by list is sent, and World Rules that not everyone knows are not pinned. Search can still find one that X knows.

**What counts as X knowing** is what View as shows for X (ADRs 0028, 0034), so the canvas and the agent agree:

- X knows a secret only when listed, even one about X.
- A group means that group's own Node, not its members.
- For two people at once, the agent asks which one to answer for.
- Asked what X knew at a past date, it says the World does not record when things were learned.

**Descriptions** such as "the captain who guards the gate" are not worked out here. That is part of building (ADR 0039).

We rejected fixed phrases ("what does X know") as the way to recognise such a question: they miss "Would Perrin have heard about the cult?". We also rejected a picker, because the DM should only need to type.

## When the question is unclear

The reading step also says what is missing from the question, if anything. The agent then sends an **Ask**: a chat message with two to four numbered options, for example "Do you mean 1. Duke Perrin or 2. the Duke of Orvane?". The DM types a number or answers in their own words. It needs no other control. The reading step runs again with the reply, and the agent may ask again, up to **four Asks** for one question. It asks only for what it needs to understand the question, and usually that is nothing.

**Code owns an open Ask, not the model,** because a small model could mix up an answer and a new question:

- A number, or text that matches one option, is the answer. Code puts the choice into the question and goes on.
- Any other text closes the Ask and is read as a new message. An answer in the DM's own words still works, because the reading step sees the chat history.
- Only the newest Ask can be open. Closing the app or opening another chat closes it. It stays in the chat as text.
- Code counts the Asks. The count starts again only once the agent has answered the question, or when the DM types a new one.

After the fourth it answers with what it has. If the question is about what someone knows and it still cannot tell who, it answers as for the DM, and code opens the answer with "I couldn't tell who you meant, so this is everything your World records."

## Citations

Models often answer correctly and forget to cite. The baseline is **name matching**: code cites every supplied Node the answer names. On the 300-Node World this took the 4B model from 75 to 95 of 102 correct and the 2B model from 62 to 89, with no extra call.

The DM can click a citation in two places: the Node's name in the answer, which code makes a link where it matched, and a chip for each cited Node under the answer. Both open the Node.

## What the DM sees while waiting

"Reading your question...", then "Looking through your World...", then the answer as it is written. Links and chips appear when the answer is complete. Cancel works at every stage.

## Chat history

The history share is small (400 tokens on Large, 250 on Small, ADR 0035), and one answer can be 512, so even the newest exchange may not fit whole.

- While the whole chat fits the share, it is sent as it is.
- After that it is **compacted**: the model keeps one running summary of what the chat is about and what still matters, and drops what does not. The newest exchange is summarised too, not kept whole.
- **Code keeps what follow-ups need,** beside the summary and never through the model: the DM's last message, and the titles of the Nodes the last answer cited. So "does he have a brother?" still works when the summary is poor.
- It runs after an answer, in the background, so the DM does not wait for it. A new message cancels it. If it fails or is cancelled, the older summary is sent with what code keeps.
- The panel shows one line, "Earlier messages were summarised", which opens to show the summary. The summary is saved with the chat.
- The DM can also type `/compact` at any time, with an optional note on what to keep.
- The saved chat keeps every message (ADR 0023). Compacting changes only what the model is sent.
- A summary is conversation, not lore. The model is told so, and it cannot be cited.
- **For a question about what X knows, only the reading step sees the history.** The answering call gets the rewritten question and X's lore. An earlier answer may say who else knows a secret, and would otherwise reach the model.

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

**It is run after search and citations are built** (DM, 2026-12-30), before the reading step and compaction, and passing it is enough to replace the Lore Assistant. The reading step and compaction must then not lower that score. The Lore Assistant it is compared with is the one after the secrets change of ADR 0034, with the same trained models. Its first score, on the 300-Node World, is in `docs/ai/lore-assistant-baseline.md`.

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
