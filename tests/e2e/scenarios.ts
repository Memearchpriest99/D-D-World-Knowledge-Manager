// The seeded Worlds the suite drives. scripts seed them with crates/world-engine/examples/seed_world.rs.
export const SCENARIOS = {
  hierarchy: { worldName: "Eldermarch" },
  small: { worldName: "Small World" },
  large: { worldName: "Large World" },
  // World Rules over the pinned budget (ADR 0027): the Label catalogue names the rules left out.
  rules: { worldName: "Rules World" },
  // Frozen by the seed tool at an old schema (schema-guard: frozen): opening it upgrades it. Named after the frozen builder's World.
  frozen: { worldName: "Eldermarch" },
} as const;

export type Scenario = keyof typeof SCENARIOS;
