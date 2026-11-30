// The seeded Worlds the suite drives. scripts seed them with crates/world-engine/examples/seed_world.rs.
export const SCENARIOS = {
  hierarchy: { worldName: "Eldermarch" },
  small: { worldName: "Small World" },
  large: { worldName: "Large World" },
} as const;

export type Scenario = keyof typeof SCENARIOS;
