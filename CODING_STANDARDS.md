# Coding standards

Judgement calls for review. Mechanical rules belong in `scripts/check.sh` or in tests, not here.

- Accessible names and roles survive a restyle. A visual change must not rename a control or change its role.
- Button labels use title case. Other UI copy uses the same wording for the same action on every screen.
- Colours, spacing and type come from `src/tokens.css`. Contrast is checked by the contrast test in `tests/ui/tokens.test.ts`.
- The Tauri layer (`src-tauri/`) converts types and errors only. Rules live in `crates/world-engine`.
- Every new writing engine command uses the shared write path and is registered in the revision test table (`tests/revision.rs`). To be enforced by a test (planned).
- An ADR statement lives in one place. When a later decision changes it, edit the ADR rather than adding a second statement that disagrees.
- Docs do not restate `package.json` scripts or the directory layout. Link to the file instead.
