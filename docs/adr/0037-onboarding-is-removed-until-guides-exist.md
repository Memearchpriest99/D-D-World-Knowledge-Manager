# Onboarding is removed now, and its content is kept as documents until Guides replace it

status: completed (DM decision, 2026-12-25; built 2026-12-28). Does not depend on ADRs 0034 to 0036. Supersedes ADR 0014, and the parts of ADR 0023 on creating onboarding summaries.

Onboarding's three modes will return as Guides inside the World Agent (ADR 0032). Until then the separate panel is one more feature to keep working and to change along with everything else. The app is still in development and nobody depends on it, so it goes now instead of when Guides are ready.

## What goes

- The onboarding panel, its offer after Create World, and the stage checklist shown without a GPU. A new World opens blank.
- The code only onboarding uses: its harness, prompts, commands, summary drafting and tests, and `data/onboarding/modes.json`. It is deleted, not hidden. Git keeps it.

## What stays

- **Its content, as documents,** written before the code is deleted. `docs/guides/` gets one document each for Top-Down, Bottom-Up and Conversational, with the stage list, each stage's guidance and opening question, and the prompt, word for word. A fourth document holds what they share: the harness, redo and summary prompts, and the rules that held up (the harness owns the stages, only the DM moves to the next one, and nothing is written without approval).
- **Saved onboarding summaries.** They stay in the World file and can still be opened and deleted. No new ones are made.
- Proposals from Session Logs (ADR 0009), which do not use onboarding.

## Consequences

- Until Guides exist, a new World has no guided start, and the README must stop promising one.
- The ADR on Guides starts from `docs/guides/`, not from ADR 0014.
