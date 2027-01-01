# World Rules are Nodes that are always in the AI's context

status: built (post-v1 ticket 18). The budget and its measure are decided below; the provisional mark (ADR 0030) is built (post-v1 ticket 36).

_Amended by ADR 0037 (built): onboarding was removed, so what this ADR says about onboarding turns and summaries no longer applies. The Lore Assistant and session proposals still get the pinned World Rules._

Retrieval (vector search, then a 2-hop expansion) reaches only Nodes near the question, so setting-wide premises such as "there is no spellcasting", "opposite elements never combine" or "one attuner per relic" would never reach the model, which would fill the gap with defaults from its training. A built-in Label `World Rules`, recognised by name like `Session Log` (ADR 0003), marks Nodes whose hook and traits are sent on every AI turn: each onboarding turn (ADR 0014), each lore assistant answer and each model-assisted session proposal (ADR 0009). The Lore Assistant is sent each rule's secrets, each with who knows it. Session Log prompts get the rules without secret texts, to save space (ADR 0034).

The pinned text has a fixed token budget set at implementation, so rules must be short, and the app warns when a World is over it.

The engine does not enforce a rule. A rule is text for the DM and the model, and an unmet rule is the DM's call, so "one attuner per relic" is a World Rule, not a constraint on Edges. This follows ADR 0003: structure stays free and rules live in prose.

**Details.**
- The pinned text is identical on every turn and placed at the start of the prompt, so the inference process can reuse its cache of it. A rule that is also retrieved by search is sent once.
- If the pinned text is over the budget, rules are included in a stable order (the DM's own order, then id) until the budget is full, and the rest are left out. The warning names the rules left out.
- The budget is set per VRAM class (ADR 0010), because tokens differ by model and the Small class has little context. It is measured with the active model's tokenizer.
- A rule's secrets are included like any other Node's. A rule marked `Needs detail` (ADR 0030) is marked provisional in the pinned text.
- On upgrading a World that already has a custom Label named `World Rules`, that Label becomes the built-in one and keeps its Nodes.

## Decided at implementation

- **Budget, per class, in the tier file.** Each tier in `data/ai/model-tiers.json` has `pinnedRulesTokens`: Small 384, Large 512 (both backends). Both classes run at the same 4096-token context (`contextLength`), so the difference is the model: the 2B Small model degrades more with a long prompt, so it takes the smaller share. The budget is about 9% (Small) and 12.5% (Large) of the context. The onboarding turn reserves 1536 tokens for its reply and the lore assistant 512, and the onboarding harness prompt and mode take about 1,400 characters, so the pinned text fits beside them with room for the summary and the last messages. The tier file validator refuses a budget of 0 or one at or above the context.
- **Measure.** The engine builds the pinned text without a running model, so the count is `ceil(ascii characters / 3)` plus two tokens for each other character (ticket 34: a non-ASCII character is about one token, so a third of one undercounted CJK and other non-English text). The estimate is conservative for English (about four characters per token is typical). The sidecar's tokenizer is not called yet; a measured count is a follow-up.
- **Order and cut.** Rules are taken in Node id order, which is the order the DM created them: the World has no reorder control for Nodes. The first rule that does not fit ends the text, and it and every later rule are named as left out.
- **Where the text goes.** It opens the system message of each prompt, before the prompt's own instructions, so it is the same at the start of every turn. The lore assistant's system prompt now says "the World Rules and the lore entries".
- **No duplicate.** The lore assistant drops a pinned rule from the retrieved lore entries and from its sources, and it can still cite the rule by its number. Onboarding leaves the pinned rules out of the accepted-content summary. The session proposal prompt has no retrieved Nodes, so it needs no check.
- **Secrets.** The lore assistant includes the secrets of rules, each with who knows it. Session Log prompts get the rules without secret texts (ADR 0034).
- **Warning.** Settings, Labels: a note under the Label list names the rules left out and the budget. It counts the text the Lore Assistant sends, secrets included, against the budget of the tier in use (the smallest tier's when none is loaded).
- **Onboarding offers the model no World Rules Label**, as it offers no Session Log Label.
- **Provisional mark.** `world_rules::is_provisional` is the seam for `Needs detail` (ADR 0030). It returns true for a rule that carries the built-in `Needs detail` Label (ADR 0030, ticket 36).
- **Schema 13** adds the built-in Label in the upgrade chain, so a new World and an upgraded World get it the same way. Golden fixtures list it.

## Known gaps

- The count is an estimate. A measured count with the active model's tokenizer, and a per-model check of the rules against real answers, are not done; the fake backend tests check what is sent, not what a model answers.
- A DM cannot reorder rules; the order is creation order (see above).
- The onboarding summary (ADR 0023) does not get pinned rules: it summarises accepted Nodes only, by design.
- The World Agent (ADR 0032) should call `inference::pinned_rules` for its turns.
