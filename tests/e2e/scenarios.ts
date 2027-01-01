// The seeded Worlds the suite drives. scripts seed them with crates/world-engine/examples/seed_world.rs.
export const SCENARIOS = {
  hierarchy: { worldName: "Eldermarch" },
  small: { worldName: "Small World" },
  large: { worldName: "Large World" },
  // The large World with every Edge of the Hub known only by Citizen 001 (ADR 0034): each Known by field lists Nodes.
  "large-known-by": { worldName: "Large World" },
  // World Rules over the pinned budget (ADR 0027): the Label catalogue names the rules left out.
  rules: { worldName: "Rules World" },
  // A calendar (ADR 0026) with an Edge dated 100 to 140, an Event in 500 and an undated Edge: the as-of view (ADR 0031).
  calendar: { worldName: "Calendar World" },
  // The calendar World with one Era, so the Timeline's axis has a width (ADR 0031).
  "calendar-eras": { worldName: "Calendar World" },
  // Audiences (ADR 0028): an Edge known only by the Cult, viewed as the Aldric in "View as" (ticket 02).
  audiences: { worldName: "Audience World" },
  // Tree mode's View as (ADR 0018, ADR 0028): a containment Edge to Harbour known only by the Cult.
  "audiences-tree": { worldName: "Audience Tree World" },
  // One onboarding summary saved before onboarding was removed (ADR 0023, ADR 0037), to open and delete in Settings.
  summary: { worldName: "Summary World" },
  // Frozen by the seed tool at an old schema (schema-guard: frozen): opening it upgrades it. Named after the frozen builder's World.
  frozen: { worldName: "Eldermarch" },
  // Frozen just before secrets had knowers (ADR 0034): a secrets text with two mentions, and the DM's own Label "secret".
  "frozen-secrets": { worldName: "Eldermarch" },
  // Frozen just before Known by had levels (ADR 0034): the built-in Secret Label, secrets and an Edge, each with and without knowers.
  "frozen-levels": { worldName: "Eldermarch" },
} as const;

export type Scenario = keyof typeof SCENARIOS;
