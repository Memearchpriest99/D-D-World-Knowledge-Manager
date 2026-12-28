// Shared helpers for the end-to-end specs: reading the canvas probe and the Nodes list.
import { expect, type Page } from "@playwright/test";
import type { ProbeCanvas } from "./lib/geometry";

/** The live canvas as the probe reports it, or null when that view is not on screen. */
export async function readCanvas(page: Page, kind: "graph" | "tree"): Promise<ProbeCanvas | null> {
  return page.evaluate((k) => window.__e2e?.canvas(k as "graph" | "tree") ?? null, kind);
}

/** Opens the settings dialog from its gear and waits for it. */
export async function openSettings(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Settings" })).toBeVisible();
}

/** Closes the settings dialog with Escape and waits for it to go. */
export async function closeSettings(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Settings" })).toBeHidden();
}

/** Puts a Label on the Node whose card is open, from the card's Add label list. */
export async function addLabel(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "Add label", exact: true }).click();
  await page.getByRole("list", { name: "Labels you can add" }).getByRole("button", { name, exact: true }).click();
  await expect(page.getByRole("button", { name: `Remove ${name}`, exact: true })).toBeVisible();
}

/** Selects a Node from the Nodes list by its exact title. */
export async function selectNode(page: Page, title: string): Promise<void> {
  await page.locator("[data-node-item]").getByRole("button", { name: title, exact: true }).click();
}
