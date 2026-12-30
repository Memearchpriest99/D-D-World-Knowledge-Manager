# Coding standards

Judgement calls for review. A rule that a test or script enforces names it on its line, so review does not repeat it.

- Accessible names and roles survive a restyle. A visual change must not rename a control or change its role.
- Button labels use title case. Other UI copy uses the same wording for the same action on every screen.
- Colours, spacing and type come from `src/tokens.css`. Enforced by "no colour literals in src outside src/tokens.css, and styles use var(--token)" (`tests/ui/scan.test.ts`). Contrast: "band tag text and Node labels meet 4.5:1 on every band" (`tests/ui/tokens.test.ts`).
- The Tauri layer (`src-tauri/`) passes engine types through, converts errors, and holds window and desktop concerns (close handling, logging, data folders, the delete-Label refusal). It declares no wire mirror of an engine type. Enforced by "the_tauri_layer_holds_no_sql_and_does_not_import_rusqlite" and "the_tauri_layer_declares_no_wire_mirror_of_an_engine_type" (`crates/world-engine/tests/scan.rs`).
- Every World write goes through the shared write path in `crates/world-engine/src/undo.rs`. Enforced by "sql_writes_stay_on_the_shared_write_path_migrations_or_the_allow_list" (`scan.rs`).
- Every new writing engine command is registered in the undo harness table (`tests/revision.rs`). Enforced by "every_public_engine_function_that_takes_a_path_is_registered_in_the_command_table" and, for undo, "every_writing_command_undoes_and_redoes_the_world_exactly".
- Every Tauri command is in that table or on TAURI_ONLY. Enforced by "every_tauri_command_is_in_the_undo_harness_table_or_on_the_tauri_only_list" (`scan.rs`).
- The UI writes through `mutate()` in `src/WorldRevision.tsx`. Enforced by "UI writes go through mutate(): writing commands are invoked only from src/WorldRevision.tsx" (`scan.test.ts`).
- An element with `role="switch"` is an `<input type="checkbox">`, so its state shows on screen. Enforced by "every role="switch" in src is an <input type="checkbox">, so its state shows on screen" (`scan.test.ts`).
- Only the Markdown files on the allow-list are tracked. Enforced by "only the allow-listed Markdown files are tracked by git" (`scan.test.ts`).
- e2e runs happen in the background and are never seen on screen: `npm run e2e` runs the suite on a hidden desktop (`scripts/lib/hidden-desktop.ps1`). A CI runner (`CI` set) runs it on its own desktop instead, which nobody watches (`tests/e2e/lib/launch.ts`). A change to the e2e scripts or harness keeps it that way, and nothing opens a window on the user's desktop. Enforced by the e2e global setup, which refuses to start a suite that was not launched through `npm run e2e` or on CI (`tests/e2e/global-setup.ts`).
- Old-schema fixtures are frozen copies in `crates/world-engine/tests/support`. Enforced by "a_frozen_version_eight_world_has_the_same_tables_and_columns_as_a_new_world" (`schema_v8.rs`).
- Formatting and lints: rustfmt and clippy with `-D warnings`, enforced by `scripts/check.sh`.
- An ADR statement lives in one place. When a later decision changes it, edit the ADR rather than adding a second statement that disagrees.
- Docs do not restate `package.json` scripts or the directory layout. Link to the file instead.
- Three promises to users hold (ADR 0006; end-user agreement, clause 5): no World content leaves the machine; the only network request is the model and engine download from the project's model release; a diagnostic bundle is written to disk and never uploaded. A change that adds a network call, a download source or an upload (a crash report included) is refused until the ADR and the agreement change. Enforced in part by `npm run check:network` and `tests/e2e/csp.e2e.ts`; nothing yet checks the download source.
- Every serde type on the Tauri wire is camelCase and listed in `wire_names.rs`. Enforced by `crates/world-engine/tests/wire_names.rs` for the types it lists; a new wire type must be added.
- A component rendered per list row issues no request of its own. The parent reads shared data once and batches per-row reads.
- Read a shared fact (the calendar, as-of, Audience) through one loader or hook, and keep its pure helpers (`meanYearDays`) in a `.ts` module, not a component.
- When two parameters travel together through several commands (`as_of` and `audience`), pass them as one struct so adding a third touches one place.
- Code that measures or mirrors what the app does (the lore benchmark's prompts, limits and citation reading) calls the owning crate's exports. It holds no copy, which would drift unnoticed.
- A component past about 300 lines splits its pure logic and sub-views into modules (`TimelineMode.tsx` reached 515).
