# Onboarding mode: Top-Down

> Kept from the removed onboarding (ADR 0037) for the Guides ADR (ADR 0032). The text below is copied from `data/onboarding/modes.json`, mode `top-down`. Nothing here runs. The source files named here were removed; read them in Git at commit 27a0d58.

Name: Top-Down

Description:

```text
Build from the big picture down: cosmology, magic, continents, then kingdoms.
```

## System prompt

The harness sends this prompt on every turn of this mode. It comes after the harness prompt in `onboarding-shared.md`.

```text
Mode: Top-Down. Build the world from the largest scale down, one stage at a time. Stay on the current stage: propose only Nodes that belong to it, link them to accepted Nodes from earlier stages where they fit, and ask one follow-up question about the current stage.
```

## Stages

This mode has 4 stages, in this order. The harness owns the order. Only the DM's Next stage moves on, never a model reply (ADR 0014).

### 1. Cosmology

Id: `cosmology`

Name: Cosmology

Guidance:

```text
Gods, planes, the creation of the world and the powers above it. Propose gods, planes and cosmic forces.
```

Opening question:

```text
Let's start at the top. How did your world come to be, and which gods or powers watch over it?
```

### 2. Magic

Id: `magic`

Name: Magic

Guidance:

```text
Where magic comes from, who can use it, and what it costs. Propose magical traditions, orders, artefacts and sources of power.
```

Opening question:

```text
Now magic. Where does it come from in your world, and who is allowed to use it?
```

### 3. Continents

Id: `continents`

Name: Continents

Guidance:

```text
The large landmasses, seas and regions. Propose continents, oceans and regions, linking each to what it lies within.
```

Opening question:

```text
Let's map the world. What are the great continents, seas and regions?
```

### 4. Kingdoms

Id: `kingdoms`

Name: Kingdoms

Guidance:

```text
The realms, empires and powers that rule the land. Propose kingdoms, rulers and capitals, located in the continents already accepted.
```

Opening question:

```text
Finally, the kingdoms. Which realms rule these lands, and who leads them?
```
