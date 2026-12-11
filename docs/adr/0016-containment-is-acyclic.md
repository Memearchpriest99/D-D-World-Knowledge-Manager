# Containment Edges must form an acyclic graph

status: pending

Containment Edges read child to container (ADR 0018). If A is located in B then B can never be located in A, directly or through a chain, and no Node is located in itself: containment is a strict partial order. A may be located in C directly while also being in C through B (A in B, B in C, A in C), but C can never be located in A or B. Tree mode uses the first container (ADR 0015); the extra direct Edge is a plain redundant Edge and is not flagged.

**Only current containment Edges count.** A past containment Edge is history and is ignored by the loop check, as it is by the views. Otherwise "A was in B" would wrongly forbid "B is now in A". The engine rejects any containment Edge that would close a loop among current containment Edges, on every path that can make one current: creating it, setting the flag on a plain link, flipping a past containment Edge back to current, and accepting a session proposal (ADR 0009). Undo and redo apply inverse row changes directly (ADR 0020) and do not re-run the check; they cannot close a loop because steps are undone in strict last-in, first-out order, so each undo returns to a state that was already acyclic. Tree and hierarchy views can rely on the result. This extends ADR 0015.

On upgrading an old World, a containment Edge that closes a loop (the later Edge by id) is demoted to a plain link and the DM is told.

## Known gaps

- The engine's loop check does not yet ignore past Edges, so it can reject valid history.
- No loop check runs when a past containment Edge is flipped back to current, so that path can still close a loop. Both need a test-first fix.
