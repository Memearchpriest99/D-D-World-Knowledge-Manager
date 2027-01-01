// Shared helpers for the end-to-end specs: reading and tapping the canvas, and the Nodes list.
import { expect, type Page } from "@playwright/test";
import { pointProblem, type Box, type Point, type ProbeCanvas } from "./lib/geometry";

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

/** Who knows the Node whose card is open: its Known by field, and the level badge in the card heading (ADR 0034). */
export function nodeKnownBy(page: Page) {
  const region = page.getByRole("region", { name: "Who knows this Node", exact: true });
  return {
    region,
    badge: page.locator("#index-card .chip-level"),
    summary: region.locator("p.known-by-summary"),
    scope: (words: string) => region.getByRole("radio", { name: `${words}, this Node`, exact: true }),
    hiding: region.getByRole("checkbox", { name: "They are hiding it, this Node", exact: true }),
    knower: (title: string) => region.getByRole("checkbox", { name: `${title} knows this Node`, exact: true }),
  };
}

/** Makes the Node whose card is open known to nobody, and waits until that is saved. */
export async function makeUnknown(page: Page): Promise<void> {
  const known = nodeKnownBy(page);
  await known.scope("Nobody").click();
  // The sentence says what is saved, so it changes only once the engine has answered.
  await expect(known.summary).toHaveText("Known by nobody in the World. Only you know this.");
}

/** Selects a Node from the Nodes list by its exact title. */
export async function selectNode(page: Page, title: string): Promise<void> {
  await page.locator("[data-node-item]").getByRole("button", { name: title, exact: true }).click();
}

/** Scrolls whatever holds the canvas until the point (canvas pixels) and the reach from it are in view, lets the page
 * settle, and reads where the point then is. Runs in the page. */
async function showPoint({ kind, x, y, reach }: { kind: "graph" | "tree"; x: number; y: number; reach: Point }) {
  const canvas = document.querySelector(kind === "graph" ? "[data-testid='ego-graph']" : "[data-testid='tree-canvas']")!;
  // How far to scroll so that from..to lies inside low..high: nothing when it already does, else to the middle.
  const delta = (from: number, to: number, low: number, high: number) =>
    Math.min(from, to) >= low && Math.max(from, to) <= high ? 0 : (from + to) / 2 - (low + high) / 2;
  // From the inside out, since each pane scrolls on its own and moves the canvas within the next one.
  for (let el = canvas.parentElement; el; el = el.parentElement) {
    const at = canvas.getBoundingClientRect();
    const page = el === document.documentElement;
    const clip = page ? { left: 0, top: 0, right: innerWidth, bottom: innerHeight } : el.getBoundingClientRect();
    el.scrollLeft += delta(at.left + x, at.left + x + reach.x, clip.left, clip.right);
    el.scrollTop += delta(at.top + y, at.top + y + reach.y, clip.top, clip.bottom);
  }
  // The canvas forgets where it was on the scroll event, which comes with the next frame.
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const at = canvas.getBoundingClientRect();
  const point = { x: at.left + x, y: at.top + y };
  const hit = document.elementFromPoint(point.x, point.y);
  return {
    point,
    window: { width: innerWidth, height: innerHeight },
    covered: hit === null || canvas.contains(hit) ? null : `<${hit.tagName.toLowerCase()} class="${hit.getAttribute("class") ?? ""}">`,
  };
}

/**
 * Brings the middle of a canvas element into view and returns where it is on the page, for page.mouse. Use it for every
 * raw mouse step on a canvas: in a small window the canvas reaches below the visible part of its pane.
 * `find` picks the element's box from the canvas. It is read again until the canvas is still and the point has stopped
 * moving. `reach` is how far the pointer goes from the point (a drag), so the other end is in view too.
 * Throws when the point cannot be brought into view: a click there would do nothing.
 */
export async function pointOnCanvas(
  page: Page,
  kind: "graph" | "tree",
  find: (canvas: ProbeCanvas) => Box | undefined,
  reach: Point = { x: 0, y: 0 },
): Promise<Point> {
  const deadline = Date.now() + 10_000;
  let last: Point | null = null;
  while (Date.now() < deadline) {
    const canvas = await readCanvas(page, kind);
    const box = canvas && !canvas.animating ? find(canvas) : undefined;
    if (!box) {
      last = null;
      await page.waitForTimeout(50);
      continue;
    }
    const shown = await page.evaluate(showPoint, { kind, x: (box.x1 + box.x2) / 2, y: (box.y1 + box.y2) / 2, reach });
    if (last && Math.hypot(shown.point.x - last.x, shown.point.y - last.y) < 0.5) {
      const problem = pointProblem(shown.point, reach, shown.window, shown.covered);
      if (problem) throw new Error(`The ${kind} canvas: ${problem}`);
      return shown.point;
    }
    last = shown.point;
  }
  throw new Error(`The ${kind} canvas did not draw the element, or did not come to rest, within 10 seconds.`);
}

/** Taps the canvas Edge with this Predicate, once the canvas draws it and is still. */
export async function tapEdge(page: Page, predicate: string): Promise<void> {
  const at = await pointOnCanvas(page, "graph", (canvas) => canvas.edges.find((e) => e.label.includes(predicate))?.box);
  await page.mouse.click(at.x, at.y);
}
