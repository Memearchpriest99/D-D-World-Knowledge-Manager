# UI failures

Read this when `npm run e2e` fails (locally or in the e2e CI job), or when a UI check fails in review. Agents do not launch the app by hand: the failure bundle carries the screenshots and the state.

## Steps

Steps 1, 6 and 7 run the e2e suite or `scripts/check.sh`, so only the orchestrating (main) Claude runs them. A subagent starts from the failure bundle the orchestrator points it at, does steps 2 to 5, and reports which tests to rerun.

1. Run `npm run e2e:bundle`. Done when `test-results/e2e-failure-bundle/REPORT.txt` exists.
2. Read `REPORT.txt`. It lists each failing test with its assertion, its source file and its snapshot folder.
3. For each failing test, view `full-page.png` and `canvas.png` with the Read tool. Read `geometry.json` for canvas boxes, and `console.txt` and `app.log` for app errors. Done when you can say what the screen shows.
4. Open the Source file the report names. Decide whether the test or the app is wrong. If the app is wrong, go to step 5. If the test expects something the seeded World lacks, or uses a selector that changed, fix the test and say why (see Rules).
5. Fix the app test-first (use the `tdd` skill). For logic such as geometry, state or text, add a pure-function test in `tests/ui/` or `tests/e2e/lib/`. For behaviour only the real app shows, extend the e2e spec. Done when the new test fails before the fix.
6. Rerun only the failing test: the report prints its `npm run e2e -- -g "..."` line. `npm run e2e` rebuilds the app first when its sources changed. To run the spec files your change needs first, use `npm run e2e -- --affected` (the table is `tests/e2e/affected.json`; `--dry-run` prints the choice only). It refuses to start while another e2e run holds the lock.
7. Run `scripts/check.sh`, and `scripts/check.sh --e2e` when the UI changed. Done when both pass.

## Rules

- Never edit a test to make it pass without saying why in your report. A relaxed assertion hides a bug.
- An app bug you do not fix: report it with the snapshot folder path. Do not skip or delete the test.
- Snapshots are wiped at the start of each run. Copy anything you need to keep before rerunning.

## Where things are

- Harness and specs: `tests/e2e/`. `harness.ts` launches the app; `*.e2e.ts` are the specs.
- Seeded Worlds: `crates/world-engine/examples/seed_world.rs`; scenario names in `tests/e2e/scenarios.ts`.
- Canvas probe (read-only, present only in VITE_E2E builds): `src/e2eProbe.ts`.
- Build and run scripts: `scripts/e2e-build.mjs`, `scripts/e2e.mjs`, `scripts/e2e-bundle.mjs`.

## Window placement

- e2e runs are never seen: `npm run e2e` runs the suite on a separate Windows desktop that is never displayed (`scripts/lib/hidden-desktop.ps1`). The app windows live there, at full rendering speed, and never show on screen, in the taskbar or take focus. Look at a failure through the failure bundle's screenshots, not by watching.
- `E2E_SHOW_WINDOW=1` runs the suite on the user's desktop. Use it only when the user asks to watch a run.
- `E2E_WINDOW=1028x749 npm run e2e` runs the suite at the page size it has on a CI runner, still on the hidden desktop. Use it when a test fails only on CI.
