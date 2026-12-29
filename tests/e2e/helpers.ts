// Shared helpers for the end-to-end specs: reading and tapping the canvas, and the Nodes list.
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

/** Where the middle of a canvas element is on the page. */
export async function middleOf(page: Page, box: { x1: number; x2: number; y1: number; y2: number }): Promise<{ x: number; y: number }> {
  const surface = (await page.locator(".graph-canvas").first().boundingBox())!;
  return { x: surface.x + (box.x1 + box.x2) / 2, y: surface.y + (box.y1 + box.y2) / 2 };
}

/** Taps the canvas Edge with this Predicate, once the canvas draws it and is still. */
export async function tapEdge(page: Page, predicate: string): Promise<void> {
  const find = async () => {
    const canvas = await readCanvas(page, "graph");
    return canvas && !canvas.animating ? canvas.edges.find((e) => e.label.includes(predicate)) : undefined;
  };
  await expect.poll(async () => (await find()) !== undefined).toBe(true);
  const at = await middleOf(page, (await find())!.box);
  await page.mouse.click(at.x, at.y);
}
