# Issue tracker: Local Markdown

Issues and specs for this repo live as markdown files in `.scratch/`.

## Conventions

- One feature per directory: `.scratch/<feature-slug>/`
- The spec is `.scratch/<feature-slug>/spec.md`
- Implementation issues are one file per ticket at `.scratch/<feature-slug>/issues/<NN>-<slug>.md`, numbered from `01`, never a single combined tickets file
- Triage state is recorded as a `Status:` line near the top of each issue file (see `triage-labels.md` for the role strings)
- Comments and conversation history append to the bottom of the file under a `## Comments` heading

## When a skill says "publish to the issue tracker"

Create a new file under `.scratch/<feature-slug>/` (creating the directory if needed).

## When a skill says "fetch the relevant ticket"

Read the file at the referenced path. The user will normally pass the path or the issue number directly.

## Wayfinding operations

Used by `/wayfinder`. The **map** is a file with one **child** file per ticket.

- **Map**: `.scratch/<effort>/map.md` (the Notes / Decisions-so-far / Fog body).
- **Child ticket**: `.scratch/<effort>/issues/NN-<slug>.md`, numbered from `01`, with the question in the body. A `Type:` line records the ticket type (`research`/`prototype`/`grilling`/`task`); a `Status:` line records `claimed`/`resolved`.
- **Blocking**: a `Blocked by: NN, NN` line near the top. A ticket is unblocked when every file it lists is `resolved`.
- **Frontier**: scan `.scratch/<effort>/issues/` for files that are open, unblocked, and unclaimed; first by number wins.
- **Claim**: set `Status: claimed` and save before any work.
- **Resolve**: append the answer under an `## Answer` heading, set `Status: resolved`, then append a context pointer (gist + link) to the map's Decisions-so-far in `map.md`.

## Ticket template

Every ticket file uses this header. `Touches:` lists the repo paths the ticket will change, comma-separated, with backticks optional. A path can be a directory when the ticket changes a whole module (`src/`). `scripts/ticket-overlap.sh <slug>` reads these lines.

```markdown
# NN: Title

**What to build:** ...

**Blocked by:** None (can start immediately)

**Touches:** `path/one.ts`, `path/two/`

**Status:** ready-for-agent
<!-- **Review:** required  (risky tickets only; see reviewer.md) -->
```

Rules:

- `Review: required` in the header marks a risky ticket that needs its own review before dependents start (`docs/agents/reviewer.md`). `scripts/ticket-status.sh` shows it, and `scripts/ticket-review-gate.sh <ticket-file>` exits 1 until the `## Answer` has a `Review result:` line.
- Two tickets that share a path (the same file, or one is a directory holding the other) are chained with `Blocked by` and never run in parallel.
- Before launching a frontier, run `scripts/ticket-overlap.sh <slug>`. It exits 1 and prints each overlapping pair, such as `02 <-> 05: src/`.
- Tickets written before this rule have no `Touches:` line. They are not edited to add one; the script warns about ready tickets that lack it.

`scripts/ticket-status.sh [slug] [--frontier] [--json]` prints every ticket's number, title, status, Blocked by and Touches, for one spec or for all of them. `--frontier` lists only the startable tickets (`ready-for-agent`, with every ticket in Blocked by resolved), and `--json` prints the same data as a JSON array. Write every new ticket with the bold header lines shown above (`**Status:**`, `**Blocked by:**`, `**Touches:**`), one per line. The script also reads the older plain `Status:` header that some earlier tickets use, prints `unknown` for a ticket with no Status line, and reports a cycle in Blocked by without following it. A Blocked by item counts only when it starts with a ticket number, so prose such as "Phase 3 merged to main" is not counted.

Worked example. Ticket 05 changes the inference backend trait, which ticket 02 also changes, so 05 is chained behind 02:

```markdown
# 05: Backend trait takes a device handle

**What to build:** ...

**Blocked by:** 02

**Touches:** `crates/inference/src/backend.rs`, `crates/inference/src/fake.rs`

**Status:** ready-for-agent
```
