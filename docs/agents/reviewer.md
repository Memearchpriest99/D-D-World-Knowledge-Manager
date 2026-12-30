# Reviewer brief

How to run a review of a branch's changes. The failure to avoid is reviewing the wrong checkout.

## Run it

1. Pass an explicit working directory: the worktree path, quoted (the project path contains spaces).
2. Pass an explicit base ref: `git diff main...HEAD` run in the worktree. Use the integration branch in place of `main` when they differ.
3. Never review in the project root. Its checkout is a different state, so the diff it shows is wrong.
4. The review agent receives the diff and `CODING_STANDARDS.md`. It may read other files in the worktree when a finding depends on them.

## Conditions that hide or permit

Reading past a reversed condition is easy: a reviewer and the main Claude both approved a search filter that let secret Nodes through with secrets off and hid them with secrets on. For every condition in the diff that hides, filters or permits something (SQL flags, negated booleans and `null` cases included), substitute values by hand: one item that must be hidden and one that must be shown, with the setting on and off. Write the four results in the review. The condition is reviewed when all four match the spec.

## Pitfall: the code-review skill

The `code-review` skill reviews the changes in the current working directory. Run it from the worktree, or it reviews whatever checkout the shell is in.

## Risky tickets

A ticket that touches the inference scheduler, delivery, migrations, or async or cancellation carries `Review: required` in its header (`docs/agents/issue-tracker.md`). Its review runs from the ticket's worktree against its integration base, as in Run it. Fix the findings before any dependent ticket starts. Then append a line starting `Review result:` to the ticket's `## Answer`; `scripts/ticket-review-gate.sh <ticket-file>` checks for it. Other tickets need no review.

## Treat findings

- Reviewers and fix agents run only fast scoped checks, as in `implementer.md` (Slow CI seam). The orchestrator runs the CI seam after your fixes.
- Look first for rework causes: wire types missing from `wire_names.rs`; a request per list row; one fact read in several places; a value passed beside another in every command.
- Fix real defects test-first (use the `tdd` skill): write the failing test, see it fail, fix, see it pass.
- List judgement calls for the user, with file, line and the choice you see. Do not decide them yourself.
