# Onboarding mode: Conversational

> Kept from the removed onboarding (ADR 0037) for the Guides ADR (ADR 0032). The text below is copied from `data/onboarding/modes.json`, mode `conversational`. Nothing here runs. The source files named here were removed; read them in Git at commit 27a0d58.

Name: Conversational

Description:

```text
Tell the assistant whatever you already have in mind, in any order. It proposes Nodes and asks follow-up questions.
```

## System prompt

The harness sends this prompt on every turn of this mode. It comes after the harness prompt in `onboarding-shared.md`.

```text
Mode: Conversational. The DM brain-dumps ideas in any order. Pick out the concrete places, people, factions and things they mention, propose them as Nodes, and ask one follow-up question about the most interesting loose end.
```

## Stages

This mode has 1 stage, in this order. The harness owns the order. Only the DM's Next stage moves on, never a model reply (ADR 0014).

### 1. Open conversation

Id: `open`

Name: Open conversation

Guidance:

```text
There is one open-ended stage. Follow the DM's lead.
```

Opening question:

```text
Tell me about your world: anything you already have in mind, in any order.
```

Note: ADR 0032 keeps this mode as a Guide for its first prompt only.
