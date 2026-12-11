# Containment Edges must form an acyclic graph

status: completed

Containment Edges read child to container (ADR 0018). If A is located in B then B can never be located in A, directly or through a chain, and no Node is located in itself: containment is a strict partial order. A may be located in C directly while also being in C through B (A in B, B in C, A in C), but C can never be located in A or B. Tree mode uses the first container (ADR 0015); the extra direct Edge is a plain redundant Edge and is not flagged.

**Only current, canon containment Edges count.** A past containment Edge is history and a rumored one is hearsay; the loop check ignores both, as the views do. Otherwise "A was in B" would wrongly forbid "B is now in A". The check runs once, in the shared write path (ADR 0020): after any write that touches an Edge's containment flag, Time State, Certainty, source or target (or inserts an Edge), each touched structural Edge is checked and the write is rolled back if it closed a loop. That covers creating an Edge, `Tab` child creation, setting the flag on a plain link, flipping a past or rumored containment Edge to current and canon, accepting a session proposal (ADR 0009) and any command that moves an Edge's ends. Self-containment is refused on every path. The error names the blocking chain ("X is already inside Y, which is inside Z"). Undo and redo apply inverse row changes directly and do not re-run the check; they cannot close a loop because steps are undone in strict last-in, first-out order, so each undo returns to a state that was already acyclic. Tree and hierarchy views can rely on the result. This extends ADR 0015.

On upgrading an old World, a containment Edge that closes a loop (the later Edge by id) is demoted to a plain link and the DM is told.
