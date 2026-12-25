# The World Agent builds the World in conversation, driven by a harness on the local model, with Guides in place of onboarding and an optional MCP bridge

status: pending, under review. A recommendation, not a settled decision: it was written before ADRs 0026, 0028 and 0031 were designed in detail and built, and it is being split into smaller ADRs that can each be built and tested alone. Replaced so far: retrieval and the context by ADR 0035, answering by ADR 0036, the benchmark by ADR 0033. DM Secrets are redefined in ADR 0034, and onboarding is removed ahead of Guides by ADR 0037. Where they disagree with this ADR, they win.

Not built yet. Its prerequisites are built: in-world dates (ADR 0026), Audiences (ADR 0028), and the timeline summary and "as of a date" filter (ADR 0031). Supersedes ADR 0014 in part (amended 2026-12-18: onboarding merged in as Guides).

A DM should be able to build a World by talking, without touching the canvas. The read-only Lore Assistant and the onboarding panel become one feature, the **World Agent**: one panel beside the canvas where the DM asks questions, asks for changes, and runs Guides such as Top-Down and Bottom-Up. The canvas stays, as the place where the DM sees and checks what the agent did. The Chat history is kept as before (ADR 0023): assistant chats and World Agent chats are the same `kind = 'assistant'` rows.

**The local small model is the target.** The app is free to get and free to use, so the World Agent is designed, tuned and benchmarked for the bundled models (ADRs 0006, 0010), today Qwen3.5-2B and 4B. A DM may also connect their own agent over MCP (below), but that is an option, never the measure.

## A harness drives each turn, not the model

Small models handle open-ended tool calling badly: they loop, invent arguments and lose results, and each step spends the small context. So, as with onboarding (ADR 0014), the harness owns the loop and every turn has the same shape:

1. **Retrieve first.** Vector search plus the 2-hop expansion run on the DM's message before the model sees it, together with the pinned World Rules (ADR 0027) and the timeline summary (ADR 0031). Today's Lore Assistant retrieves up to 6 Nodes and their 1-hop Edges only.
2. **One constrained reply.** The model returns one JSON reply under a schema (constrained decoding, ADR 0022) with, in this order: what it found (the existing Nodes it relies on, by id), its answer, and its actions. The model has at most one or two tools, such as "look up more about Node X", which the harness runs and then asks again.
3. **The harness checks.** Every id must exist, every action is validated, and each valid action becomes a Proposal. A bad reply is retried once, then fails with the usual message.

**Actions** are proposed changes (create or edit a Node, add, edit, end or reverse an Edge, with Time State, Certainty and in-world dates) and **Ask**: one question to the DM with two to four options, such as "Rivendell, Lothlórien or Mirkwood?". One option may be marked recommended, and the DM may always type their own answer instead. An Ask writes nothing and is the only action in its reply; the DM's answer is the next message. There is one question per turn, never a round of several, because several overload a small model's reply and context. An Ask also settles an ambiguous match ("the existing Smaug, or a new dragon?").

## Guides replace the onboarding modes

Onboarding (ADR 0014) is no longer a separate panel. Its modes become **Guides**: packages the World Agent loads that configure the same harness for a task.

- **A Guide is data only.** It holds its instructions, an optional stage list, which actions it may use (an interview Guide mostly Asks; a review Guide proposes no new Nodes), and how much the harness retrieves first. The loop above is the same for every Guide; a Guide cannot change it. Guides live in a data file, like the modes in `data/onboarding/modes.json` today, so a Guide is added or corrected without code changes.
- **Built-in Guides:** Top-Down, Bottom-Up and Conversational (the former modes, with their stage lists and prompts), and an interview Guide that asks the DM about one Node a question at a time, each with a recommended answer. Conversational is close to a plain World Agent chat and stays as a Guide only for its first prompt.
- **Stages are owned by the harness,** as in ADR 0014: the panel shows a stage bar, and only the DM's Next stage moves on, never a model reply.
- **The DM starts a Guide,** from the panel's Guide picker, any time, optionally on a Node (Bottom-Up on a new town in an existing World centres retrieval on that Node). The agent may suggest one through an Ask ("Want to run Bottom-Up for Hollowmere?"), and it starts only if the DM picks it. The agent never starts a Guide on its own, because a small model misjudges intent too often. Create World opens the World Agent with the Guide picker showing.
- **A Guide chat is an ordinary chat.** It is saved in the Chat history and deleted like any other. This replaces ADR 0023's rule that an onboarding chat is never stored. At the end of a Guide in which at least one Proposal was accepted, the Onboarding Summary (ADR 0023) is still offered: drafted from the accepted Nodes only, edited and saved by the DM, or discarded.
- **Without a GPU** the DM gets the Guide's stage names as a checklist, as before, and the Guides are also offered to MCP clients as MCP prompts (below), so the DM's own agent can run them.

## Acknowledge what exists before inventing

The model must use the World before adding to it. This is enforced by the harness, not asked for in the prompt:

- Retrieval always runs before the model speaks (step 1).
- The reply lists what it found before what it proposes (step 2).
- **No blind new Nodes.** Every proposed new Node is matched against existing Nodes by title and by embedding similarity. A likely match turns the Proposal into "use the existing Node X?", or marks it "similar to X" when unsure. This check is in the engine, so MCP clients get it too.

## Two kinds of inference, kept apart

- **Derived by rule:** facts the graph already implies, such as transitive containment, who is located where at an in-world date, or what an Audience knows (ADR 0028). These are deterministic query tools and store nothing.
- **Invented by the model:** new lore that fits. It always arrives as a Proposal, as a `rumor` Edge or a Node labelled `Needs detail` (ADR 0030), never as canon. The DM promotes it.

## Every write is a Proposal (ADR 0009 unchanged)

- **One Proposal flow,** for chats, Guides and MCP clients alike: the DM accepts, edits, declines, or sends a Proposal back with a note ("make this a Faction") to redo just that item. An item can be sent back three times; after that the DM edits or declines it. This settles ADR 0014's open gap on uncapped retries.
- **Pending Proposals stay with the message that made them,** are saved with the chat and can be accepted later. Before acceptance each is checked against the World as it is now; one whose Node was deleted or changed is marked stale and cannot be accepted as it is.
- **Accepting several Proposals at once is one Undo step,** through the shared write path (ADR 0020).
- **Pending Proposals take a fixed share of the context.** The model must see them so it does not propose them again, so each is sent as one compact line (`pending: [Thranduil] -> [rules] -> [Mirkwood]`); details stay in the chat. Their share is fixed, starting at about 15% of the context. When the pending list would go over it, the World Agent does not run another turn: it shows the list and the DM accepts or declines until it fits. Accepted Proposals leave the context (retrieval brings them back when relevant). A declined one leaves a one-line note for the rest of the chat, so it is not proposed again.
- **Auto-accept.** The DM may switch it on for one chat or one MCP connection. Proposals are still made, then accepted for the DM, one Undo step per agent turn, labelled "World Agent: …". It is off for every new chat and connection. Turning it on warns that Proposals will be approved automatically, and the panel stays visibly marked while it is on. Only the DM can turn it on, never the agent. ADR 0009 still holds: the DM chose to accept in advance.

## Secrets

The DM toggles DM Secrets per chat, as today (ADRs 0006, 0012), and per MCP connection. The agent can never change the toggle. With it off, the engine strips secrets before anything reaches the model or the client, so they cannot be asked for.

## Context and memory

The agent starts at the measured 4096-token context. A DM may opt in to a larger agent context, which may lift ADR 0010's 4 GiB cap. **Hard rule:** the generation model, the embedding model, the context and their buffers together never exceed 50% of the chosen GPU's free VRAM, measured as in ADR 0022. A context that would cross it is refused, or a smaller tier is used. The default and the size of the larger option come from the benchmark.

## The MCP bridge (optional)

A DM may connect their own agent (a local client, or a hosted one they choose) through the Model Context Protocol.

- **The bridge runs inside the running app.** A small stdio program (`dm-world-mcp.exe`) that the client launches forwards requests over loopback to the open app. Writes go through the app's single write path, Proposals appear in the app's review queue, and Undo covers them. With no World open, the bridge answers "open a World in the app first". The bridge never opens a `.world` file itself, because a second writer would break the cache and the revision (ADR 0008).
- **The tools are the harness's own,** offered raw: retrieval, the rule-derived queries, and the proposal actions with the duplicate check. A strong client drives itself, without the fixed loop.
- **Guides are offered as MCP prompts,** with their stage lists, so a client can run Top-Down or Bottom-Up. The client's Proposals land in the review queue like any other.
- **A connection panel** shows while a client is attached: its name, its secrets toggle and its Auto-accept switch, both off by default and changed only by the DM. The client's Proposals are labelled with its name.
- **It works without a GPU,** because it needs no local model. Without a suitable GPU it is the only agent available (ADR 0010).
- **ADR 0006 is amended:** the app still makes no outbound calls, but it may accept inbound connections on loopback for the bridge. The network check allows that listener and nothing beyond loopback. What the DM's own client sends elsewhere is the DM's choice; the connection panel says so.

## Benchmark

The World Agent is measured with a repeatable suite of questions and tasks with known answers, run only on a real GPU and only when opted in (like `DM_AI_REAL`), never in CI. It scores the local tiers only. It is a quality bar for those tiers, not a hard release gate at first.

- **Two Worlds.** A large **counterfactual Middle-earth**, built from the Lord of the Rings, by hand or by an agent reading the wiki under the developer's supervision, with a share of facts deliberately changed (for example, Círdan held Vilya). Answers that match the books instead of the World show the model answering from memory, not the graph. This World is copyrighted material, and the wiki's licence (CC BY-SA) does not fit Apache-2.0, so it is private and gitignored, and is never committed or shipped. A smaller **original synthetic World**, which no model has seen, is the public baseline in the repo.
- **Scoring is deterministic.** A question lists the Node ids the answer must cite and the key facts it must contain, for example Smaug, TA 2770, TA 2941. A task is checked on its actions. For example, "Create an Elven smith" passes with an Ask offering the three Elven realms, or with a Smith Node contained in one of them. Cases also score valid actions, duplicates avoided and nothing invented when a match existed. No judge model: a local one is too weak to grade a local agent, and a hosted one breaks ADR 0006.
- **Time** is asked with in-world dates and Eras (ADR 0026). "Who lives in Erebor?" is answered from Time State, and "who lived in Erebor in year 500?" from the "as of a date" filter (ADR 0031). An Edge's dates and its Time State may disagree (ADR 0026), so the suite covers both questions.

## Consequences

- The Lore Assistant panel, its commands and its docs are renamed to World Agent. Its saved chats carry over unchanged.
- The onboarding panel is removed. `inference::Onboarding`, `modes.json` and the onboarding Proposal type are folded into the World Agent's harness, Guide file and Proposal flow. ADR 0014's stage rules and data-file approach carry over; its separate panel and "offered only right after Create World" do not.
- Guide chats are stored, so the World file grows by the size of each Guide chat the DM keeps.
- Engine work: the proposal actions for every kind of Node and Edge edit, the duplicate check, the rule-derived queries, saved and stale-checked pending Proposals, and the context budget for them.
- An MCP bridge executable, a loopback listener in the app, and a change to the network check, all shipped and kept up to date.
- Logging follows ADR 0021: agent turns, Proposals and MCP requests log ids, counts and lengths, never text, unless verbose AI logging is on.

## Known gaps

- The default context, the size of the larger option and the pending share (about 15%) are set by the benchmark.
- Which rule-derived queries ship first is not decided.
- Audience-aware answers ("what does X know") are not built. The engine's audience filter is ready (ADR 0028) and must run before anything reaches the model. A Proposal may name an Audience only when the DM's message says who knows it.
- The model is not yet given Edge dates, Node dates or Audiences: the Lore Assistant's context lists an Edge's Predicate, Time State and Certainty only.
- Nothing has tested whether the bundled models can do this turn within 4096 tokens. The checks in `docs/ai/model-tier-spike.md` predate this design.
- How the bridge finds the app (a fixed port, or a port the app writes to a file) and how a client is shown as attached are not decided.
- Whether an MCP client may start or continue a Chat history entry is not decided. For now its Proposals live only in the review queue.
- Guides the DM writes themselves are not decided; only built-in Guides ship at first.
- The interview Guide's question list and when it stops are not drafted.
