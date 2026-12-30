# Implement a spec (the `/implement-spec` skill)

The whole process is here. The local skill `.claude/skills/implement-spec/SKILL.md` is gitignored and only points to this file.

Argument: the feature slug, so the spec is `.scratch/<slug>/spec.md` and the tickets are `.scratch/<slug>/issues/NN-*.md` (see `docs/agents/issue-tracker.md`).

The goal is one integration branch that implements the whole spec, then a draft PR into `main`.

The tickets are a **task graph**, not a list of steps. Each has `Blocked by:` and `Status:` lines. The **frontier** is every ticket whose status is `ready-for-agent` and whose blockers are all `resolved`.

Talk to subagents sparsely. Pass **context pointers** (paths to the spec, ticket, ADRs, earlier commits), not copies of their contents. A brief states the result the DM should see and the decisions already made, and leaves the code to the agent. When you do name a mechanism, trace it through the code first: a brief that told the implementer to fold the canvas by its hidden Nodes made a bug that would have crashed it.

Tests, code and review come from different agents, so that nobody checks their own work. Name the model when you start each one:

| Role | Model | Does |
|---|---|---|
| **Test writer** | Opus | Writes the tests from the spec and commits them. The tests are the contract. |
| **Implementer** | Haiku | Makes them pass without changing them. |
| **Reviewer** | Sonnet, fresh | Reads the diff (`Review: required` tickets, and the whole spec at the end). |

## Project rules that override the generic flow

- Never push, open a PR, or merge unless the user asks in this conversation. Stop at a local, committed integration branch and say so.
- Worktrees: create every worktree yourself, before launching agents, with `scripts/new-worktree.sh <name> <base-ref>` (set `INTEGRATION=<integration-branch>` or pass it as the base). Agents racing to create worktrees collide. Do not use the Agent tool's `isolation: "worktree"`.
- Quote every path: the project folder contains spaces. Shell is Git Bash on Windows.
- Implementers follow `docs/agents/implementer.md` and use /tdd at the seam the spec names. Reviewers follow `docs/agents/reviewer.md` and `CODING_STANDARDS.md`.
- Do not have agents launch the app to check the UI. UI checks go in `npm run e2e`; on failure follow `docs/agents/ui-failures.md`.
- Use the vocabulary in `GLOSSARY.md` and respect `docs/adr/`. Where the README and an ADR disagree, the ADR wins.
- `Khazan.world` is the only test World to touch; copy it to `Khazan.world.bak` first and never commit it.
- `.scratch/` is gitignored: ticket status changes are local edits, not commits.
- Tickets that touch the same files must not run in parallel. Before launching a frontier, run `scripts/ticket-overlap.sh <slug>` (each ticket lists its paths on a `Touches:` line). It compares each ready ticket with every other ready ticket and with every claimed one, and names a claimed ticket in its output. If it exits 1, do not start the overlapping tickets together: chain them with `Blocked by`. A ready or claimed ticket with no `Touches:` line gets a warning; read it and decide.

## Steps

1. Read the spec and every ticket. Build the task graph and list the frontier. If a ticket is not `ready-for-agent` or the spec lacks a seam, stop and tell the user.
2. (Optional) One exploration subagent writes notes to a folder outside the repo (the scratchpad) so implementers skip re-exploring.
3. Create the integration branch from `main` (`scripts/new-worktree.sh <slug>-integration main`). Do not open a PR yet.
4. For each frontier ticket: run `scripts/ticket-overlap.sh <slug>` first (see the rule above). Then create its worktree off the integration branch, set its ticket `Status: claimed`, and run a **test writer** in the background. When it reports, run its tests on the unchanged code: each must fail for the reason it was written for (a test that cannot compile yet counts as failing). Then run the **implementer** in the background. The brief of each is only: its role (test writer or implementer), the ticket path, the spec path, the worktree path, the integration branch name, and "follow `docs/agents/implementer.md`" (seams are pre-agreed there; do not ask the user to confirm them). Each runs only the fast scoped checks that brief allows (never `cargo test`, `scripts/check.sh` or `npm run e2e`), commits on its own branch, and reports.
5. When an implementer finishes, read its diff and run the tests it could not. `npm run e2e` runs **alone**: start no cargo build, test run or install beside it, and wait for agents that may compile Rust, because a busy machine makes its waits time out and reads as a failure. When agents on parallel tickets both compile Rust, give the second its own `CARGO_TARGET_DIR` in its brief: in `target-shared` they wait for each other and rebuild each other's work. Then a **merger subagent** (or you) merges that branch into the integration branch with a merge commit and resolves conflicts. Set the ticket `Status: resolved` and append `## Answer` with a pointer to the commit. Before you set `Status: resolved` on a ticket whose header has `Review: required`, run `scripts/ticket-review-gate.sh <ticket-file>`; if it exits 1, do not resolve the ticket until a line starting `Review result:` is recorded in its `## Answer` section.
6. If the frontier changed, launch the next implementers. Repeat steps 4 to 6.
7. When every ticket is resolved, run `scripts/check.sh` (add `--e2e` if any UI changed) on the integration branch, then `/code-review` it, run from the integration worktree against `main...HEAD` (never from the project root; see `docs/agents/reviewer.md`). Fix everything it raises (test writer first, then implementer) and re-run the check. A check counts only when its output holds the `RESULT:` line, which is printed last; a run without it is still running or died.
8. Report to the user: the branch name, what passed, what was not verified. Offer to push and open a draft PR into `main`; only do so when asked. When a PR exists, mark it ready for review only when asked.
9. After the user says the work is merged, clear its worktrees: show the user the dry-run list, and remove them when they agree. Remove a ticket worktree only after its agent's final report has been handed back; an interim notice such as "waiting on its own background work" is not final. A worktree at the integration tip with no commits of its own is kept, since it may be in use. Run `scripts/clean-worktrees.sh --dry-run <integration-branch>` first, then without `--dry-run`. The script does not see gitignored files, so first check for results worth keeping, such as model runs in `target/world-bench/`. The script lists every merged worktree, other work's included: if the dry run names one that is not this spec's, do not run it without `--dry-run`; remove this spec's with `git worktree remove` instead.
