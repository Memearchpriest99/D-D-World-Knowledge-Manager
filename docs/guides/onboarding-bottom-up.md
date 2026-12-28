# Onboarding mode: Bottom-Up

> Kept from the removed onboarding (ADR 0037) for the Guides ADR (ADR 0032). The text below is copied from `data/onboarding/modes.json`, mode `bottom-up`. Nothing here runs. The source files named here were removed; read them in Git at commit 27a0d58.

Name: Bottom-Up

Description:

```text
Build from the table outward: a starting town, its economy, its families and its key NPCs.
```

## System prompt

The harness sends this prompt on every turn of this mode. It comes after the harness prompt in `onboarding-shared.md`.

```text
Mode: Bottom-Up. Build the world outward from the place the players start, one stage at a time. Stay on the current stage: propose only Nodes that belong to it, keep them local to the starting town, link them to accepted Nodes from earlier stages where they fit, and ask one follow-up question about the current stage.
```

## Stages

This mode has 4 stages, in this order. The harness owns the order. Only the DM's Next stage moves on, never a model reply (ADR 0014).

### 1. Starting town

Id: `starting-town`

Name: Starting town

Guidance:

```text
The town where the campaign begins: its name, districts, landmarks and the region around it. Propose the town and its notable places.
```

Opening question:

```text
Where do your players start? Tell me about the town: its name, its feel and a landmark or two.
```

### 2. Economy

Id: `economy`

Name: Economy

Guidance:

```text
How the town makes its living: trades, markets, guilds, resources and who controls the money. Propose businesses, guilds and resources, located in the town.
```

Opening question:

```text
How does the town make its living? Think trades, markets, guilds and who holds the purse strings.
```

### 3. Families

Id: `families`

Name: Families

Guidance:

```text
The families and households that matter in town: nobles, merchant clans, feuding houses. Propose families and their seats, linked to the town and its trades.
```

Opening question:

```text
Which families matter here? Who is rich, who is feuding, and who is rising?
```

### 4. Key NPCs

Id: `key-npcs`

Name: Key NPCs

Guidance:

```text
The people the players will meet first: leaders, quest-givers, rivals and friends. Propose people and link them to the town, its trades and its families.
```

Opening question:

```text
Last, the people your players will meet first. Who runs things, who needs help, and who will get in their way?
```
