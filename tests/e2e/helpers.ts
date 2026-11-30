// Shared helpers for the end-to-end specs: reading the canvas probe and the Nodes list.
import type { Page } from "@playwright/test";
import type { ProbeCanvas } from "./lib/geometry";

/** The live canvas as the probe reports it, or null when that view is not on screen. */
export async function readCanvas(page: Page, kind: "graph" | "tree"): Promise<ProbeCanvas | null> {
  return page.evaluate((k) => window.__e2e?.canvas(k as "graph" | "tree") ?? null, kind);
}

/** Selects a Node from the Nodes list by its exact title. */
export async function selectNode(page: Page, title: string): Promise<void> {
  await page.locator("[data-node-item]").getByRole("button", { name: title, exact: true }).click();
}
