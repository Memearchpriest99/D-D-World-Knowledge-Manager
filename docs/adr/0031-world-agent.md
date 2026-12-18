# The World Agent builds the World in conversation, driven by a harness on the local model, with an optional MCP bridge

status: pending

Not built yet; planned after in-world dates (ADR 0026), which this ADR assumes are built.

A DM should be able to build a World by talking, without touching the canvas. The read-only Lore Assistant becomes the **World Agent**: one panel beside the canvas where the DM both asks questions and asks for changes. The canvas stays, as the place where the DM sees and checks what the agent did. The Chat history is kept as before (ADR 0023): assistant chats and World Agent chats are the same `kind = 'assistant'` rows.

**The local small model is the target.** The app is free to get and free to use, so the World Agent is designed, tuned and benchmarked for the bundled models (ADRs 0006, 0010), today Qwen3.5-2B and 4B. A DM may also connect their own agent over MCP (below), but that is an option, never the measure.

## A harness drives each turn, not the model

Small models handle open-ended tool calling badly: they loop, invent arguments and lose results, and each step spends the small context. So, as with onboarding (ADR 0014), the harness owns the loop and every turn has the same shape:

1. **Retrieve first.** Vector search plus the 2-hop expansion run on the DM's message before the model sees it, together with the pinned World Rules (ADR 0027).
2. **One constrained reply.** The model returns one JSON reply under a schema (constrained decoding, ADR 0022) with, in this order: what it found (the existing Nodes it relies on, by id), its answer, and its actions. The model has at most one or two tools, such as "look up more about Node X", which the harness runs and then asks again.
3. **The harness checks.** Every id must exist, every action is validated, and each valid action becomes a Proposal. A bad reply is retried once, then fails with the usual message.

**Actions** are proposed changes (create or edit a Node, add, edit, end or reverse an Edge, with Time State, Certainty and in-world dates) and **Ask**: a question to the DM with two to four options, such as "Rivendell, Lothlórien or Mirkwood?". An Ask writes nothing and is the only action in its reply; the DM's pick is the next message. It also settles an ambiguous match ("the existing Smaug, or a new dragon?").

## Acknowledge what exists before inventing

The model must use the World before adding to it. This is enforced by the harness, not asked for in the prompt:

- Retrieval always runs before the model speaks (step 1).
- The reply lists what it found before what it proposes (step 2).
- **No blind new Nodes.** Every proposed new Node is matched against existing Nodes by title and by embedding similarity. A likely match turns the Proposal into "use the existing Node X?", or marks it "similar to X" when unsure. This check is in the engine, so MCP clients get it too.

## Two kinds of inference, kept apart

- **Derived by rule:** facts the graph already implies, such as transitive containment, who is located where at an in-world date, or, once ADR 0028 lands, what an Audience knows. These are deterministic query tools and store nothing.
- **Invented by the model:** new lore that fits. It always arrives as a Proposal, as a `rumor` Edge or a Node labelled `Needs detail` (ADR 0030), never as canon. The DM promotes it.

## Every write is a Proposal (ADR 0009 unchanged)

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
- **A connection panel** shows while a client is attached: its name, its secrets toggle and its Auto-accept switch, both off by default and changed only by the DM. The client's Proposals are labelled with its name.
- **It works without a GPU,** because it needs no local model. Without a suitable GPU it is the only agent available (ADR 0010).
- **ADR 0006 is amended:** the app still makes no outbound calls, but it may accept inbound connections on loopback for the bridge. The network check allows that listener and nothing beyond loopback. What the DM's own client sends elsewhere is the DM's choice; the connection panel says so.

## Benchmark

The World Agent is measured with a repeatable suite of questions and tasks with known answers, run only on a real GPU and only when opted in (like `DM_AI_REAL`), never in CI. It scores the local tiers only. It is a quality bar for those tiers, not a hard release gate at first.

- **Two Worlds.** A large **counterfactual Middle-earth**, built from the Lord of the Rings, by hand or by an agent reading the wiki under the developer's supervision, with a share of facts deliberately changed (for example, Círdan held Vilya). Answers that match the books instead of the World show the model answering from memory, not the graph. This World is copyrighted material, and the wiki's licence (CC BY-SA) does not fit Apache-2.0, so it is private and gitignored, and is never committed or shipped. A smaller **original synthetic World**, which no model has seen, is the public baseline in the repo.
- **Scoring is deterministic.** A question lists the Node ids the answer must cite and the key facts it must contain, for example Smaug, TA 2770, TA 2941. A task is checked on its actions. For example, "Create an Elven smith" passes with an Ask offering the three Elven realms, or with a Smith Node contained in one of them. Cases also score valid actions, duplicates avoided and nothing invented when a match existed. No judge model: a local one is too weak to grade a local agent, and a hosted one breaks ADR 0006.
- **Time** is asked with in-world dates and Eras (ADR 0026). "Who lives in Erebor?" depends on the World's present and on Time State, and the suite checks that the agent answers accordingly.

## Consequences

- The Lore Assistant panel, its commands and its docs are renamed to World Agent. Its saved chats carry over unchanged.
- Engine work: the proposal actions for every kind of Node and Edge edit, the duplicate check, the rule-derived queries, saved and stale-checked pending Proposals, and the context budget for them.
- An MCP bridge executable, a loopback listener in the app, and a change to the network check, all shipped and kept up to date.
- Logging follows ADR 0021: agent turns, Proposals and MCP requests log ids, counts and lengths, never text, unless verbose AI logging is on.

## Known gaps

- The default context, the size of the larger option and the pending share (about 15%) are set by the benchmark.
- Which rule-derived queries ship first is not decided.
- Audience-aware answers ("what does X know") wait for ADR 0028.
- How the bridge finds the app (a fixed port, or a port the app writes to a file) and how a client is shown as attached are not decided.
- Whether an MCP client may start or continue a Chat history entry is not decided. For now its Proposals live only in the review queue.
