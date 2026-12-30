# The World Agent finds who a request means before it proposes changes

status: pending, a draft. Only described entries are settled (DM decisions, 2026-12-27 and 2026-12-30). The rest of building is still to be decided and is listed at the end. Needs ADRs 0035 and 0036. Will replace the building parts of ADR 0032.

This will decide how the World Agent changes a World through Proposals. Answering is ADR 0036, and does not look for described entries.

## Described entries

A request often describes an entry and does not name it: "the captain who guards the north gate has died". Search works from names and meaning, so it often misses that entry. On the 700-Node benchmark World, 5 of the 6 building misses of each trained model were of this kind. With everything needed in the prompt, both got 21 of 22 right.

So the reading step of ADR 0036 also runs before building, with one more job:

1. Code lists every neighbour of the entries the request names, one line each with its relationship. If the request names none, it lists the search matches.
2. The model picks one listed entry for each description, or says it is unsure.
3. Code adds the picked name to the request and searches again.
4. Unsure leads to an Ask (ADR 0036).

The model already loaded for the tier does the reading.

## What was measured

One run at temperature 0, on 149 generated requests that each describe an entry (2026-12-28):

| Model | Right | Wrong | Unsure or nothing |
|---|---|---|---|
| 4B, untrained | 118 | 19 | 12 |
| 4B, trained | 109 | 13 | 27 |
| 2B, untrained | 87 | 31 | 31 |
| 2B, trained | 16 | 37 | 96 |

- The two 4B results are too close to tell apart. Training broke this skill in the 2B model.
- **Needless picks:** on 23 requests that describe nothing, the trained 4B still picked on 15. Ignoring a pick whose description is only an entry's name cut that to 3, and right picks went from 109 to 105. That rule was chosen after seeing the answers, so it needs new requests to test it.
- Finding the entry is not enough. When the request said who was meant, the 4B model was right on 68% and invented on 32%, over the 10% limit of ADR 0038.

## Still to decide

- The list of actions, with Edge dates and Audiences.
- The check for duplicates before a new Node is proposed.
- Where pending Proposals live, when they go stale, and their share of the context.
- Sending a Proposal back, and Auto-accept.
- How this fits the Proposals that Session Logs already make (ADR 0009).
- Whether the 2B model builds at all, and whether it is trained again to read.
