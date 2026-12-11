# Containment Edges must form an acyclic graph

status: pending

If A contains B then B can never contain A, directly or through a chain: containment is a strict partial order. A may contain C directly while also containing it through B (A contains B, B contains C, A contains C), but C can never contain A or B. The engine rejects any containment Edge, whether created or flipped from a plain link, that would close a loop, so tree and hierarchy views can rely on it. This extends ADR 0015.
