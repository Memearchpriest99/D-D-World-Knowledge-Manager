// The Canvas pane at window sizes its content does and does not fit. Every scroll and click here is a real mouse step at
// a point already in the window: Playwright's click(), scrollIntoViewIfNeeded() and pointOnCanvas() scroll by script,
// which also moves a pane no person can scroll, and would hide the bug these tests are for.
import type { Locator, Page } from "@playwright/test";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { readCanvas, selectNode } from "./helpers";
import type { Box, Point, ProbeCanvas } from "./lib/geometry";

const SOURCE = { type: "source", description: "src/styles.css (.pane-canvas), src/EgoGraph.tsx, src/TreeMode.tsx" };

type Mode = "graph" | "tree";
interface Size {
  width: number;
  height: number;
}
/** The app's own window, a CI runner's small screen, and a full screen where everything fits. */
const DEFAULT: Size = { width: 1200, height: 800 };
const SMALL: Size = { width: 1028, height: 749 };
const LARGE: Size = { width: 1920, height: 1040 };

/** Runs the steps at a page size, then puts back the size the suite had, also when they fail. The failure snapshot is
 * taken after that, so a picture at the tested size is attached here. */
async function atSize(page: Page, size: Size, steps: () => Promise<void>): Promise<void> {
  const before = page.viewportSize() ?? (await page.evaluate(() => ({ width: innerWidth, height: innerHeight })));
  await page.setViewportSize(size);
  try {
    await steps();
  } catch (error) {
    const body = await page.screenshot({ timeout: 10_000 }).catch(() => null);
    if (body) await test.info().attach(`at-${size.width}x${size.height}.png`, { body, contentType: "image/png" });
    throw error;
  } finally {
    await page.setViewportSize(before);
  }
}

const pane = (page: Page) => page.getByRole("main", { name: "Canvas" });
const heading = (page: Page) => pane(page).getByRole("heading", { name: "Neighbourhood" });
const stage = (page: Page) => pane(page).locator(".graph-stage");

/** Opens the World in a mode with a drawn canvas: King Aldric's Edges, or every containment Node. Called at the tested
 * size, since the drawing is fitted to the canvas when it is made and not again when the window changes. */
async function openMode(app: AppSession, mode: Mode): Promise<void> {
  const page = app.page;
  await openSeededWorld(app);
  if (mode === "graph") {
    await selectNode(page, "King Aldric");
  } else {
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await page.getByRole("radio", { name: "All", exact: true }).click();
  }
  await expect.poll(async () => (await readCanvas(page, mode))?.nodes.length ?? 0).toBeGreaterThan(3);
}

/** Waits until the pane's heading and canvas have kept their places for 300 ms. A wheel step can scroll smoothly, and
 * Cytoscape ignores the wheel for 250 ms after any scroll. */
async function atRest(page: Page): Promise<void> {
  await pane(page).evaluate(async (el) => {
    const read = () => [...el.querySelectorAll("h2, .graph-stage")].map((e) => JSON.stringify(e.getBoundingClientRect())).join();
    const end = performance.now() + 5_000;
    let last = read();
    let since = performance.now();
    while (performance.now() - since < 300 && performance.now() < end) {
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const now = read();
      if (now !== last) [last, since] = [now, performance.now()];
    }
  });
}

/** Where an element is, and the part of the window its clipping ancestors leave for it. */
async function placeOf(target: Locator) {
  return target.evaluate((el) => {
    const { top, bottom, left } = el.getBoundingClientRect();
    let [from, to] = [0, innerHeight];
    for (let p = el.parentElement; p && p !== document.documentElement; p = p.parentElement) {
      if (getComputedStyle(p).overflowY === "visible") continue;
      const clip = p.getBoundingClientRect();
      [from, to] = [Math.max(from, clip.top), Math.min(to, clip.bottom)];
    }
    return { top, bottom, left, from, to };
  });
}

/** A point over the legend, else over the controls or the Outline heading, that is in the window now. */
async function pointOverControls(page: Page): Promise<Point> {
  const point = await pane(page).evaluate((el) => {
    for (const part of el.querySelectorAll(".graph-legend, [aria-label='Canvas controls'], .graph-toolbar, .tree-outline-section h3")) {
      const r = part.getBoundingClientRect();
      const [top, bottom] = [Math.max(r.top, 0), Math.min(r.bottom, innerHeight)];
      const at = { x: (r.left + r.right) / 2, y: (top + bottom) / 2 };
      if (bottom - top >= 4 && part.contains(document.elementFromPoint(at.x, at.y))) return at;
    }
    return null;
  });
  if (!point) throw new Error("None of the Canvas pane's legend, controls or Outline heading is in the window.");
  return point;
}

/** Turns the wheel, over the point `over` gives, until the whole target is in view. Fails when it stops moving first. */
async function wheelIntoView(page: Page, name: string, target: Locator, over: () => Promise<Point>): Promise<void> {
  let at = await placeOf(target);
  const hidden = () => at.top < at.from - 1 || at.bottom > at.to + 1;
  while (hidden()) {
    const { x, y } = await over();
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, at.bottom > at.to + 1 ? 100 : -100);
    await atRest(page);
    const next = await placeOf(target);
    const stuck = Math.abs(next.top - at.top) < 1;
    at = next;
    if (stuck) break;
  }
  const where = `${name} is at ${at.top.toFixed(0)} to ${at.bottom.toFixed(0)}, and ${at.from.toFixed(0)} to ${at.to.toFixed(0)} is in view`;
  expect(hidden(), `the wheel brings all of it into view: ${where}`).toBe(false);
}

/** Where the middle of a canvas element is on the page, read without scrolling, or null when it is out of view. */
async function visiblePoint(page: Page, box: Box): Promise<Point | null> {
  return stage(page).evaluate(
    (el, { x, y }) => {
      const canvas = el.querySelector(".graph-canvas")!;
      const r = canvas.getBoundingClientRect();
      const at = { x: r.left + x, y: r.top + y };
      return canvas.contains(document.elementFromPoint(at.x, at.y)) ? at : null;
    },
    { x: (box.x1 + box.x2) / 2, y: (box.y1 + box.y2) / 2 },
  );
}

/** Clicks a canvas element where it is drawn, with no scrolling. */
async function clickDrawn(page: Page, mode: Mode, name: string, find: (canvas: ProbeCanvas) => Box | undefined): Promise<void> {
  await expect.poll(async () => (await readCanvas(page, mode))?.animating ?? true).toBe(false);
  await atRest(page);
  const box = find((await readCanvas(page, mode))!);
  if (!box) throw new Error(`The ${mode} canvas does not draw ${name}.`);
  const at = await visiblePoint(page, box);
  if (!at) throw new Error(`${name} is drawn outside the window, so a person could not click it.`);
  await page.mouse.click(at.x, at.y);
}

const nodeBox = (title: string) => (canvas: ProbeCanvas) => canvas.nodes.find((n) => n.title === title)?.box;

/** The Edge between two Nodes, whichever way it points. */
const edgeBox = ([a, b]: readonly [string, string]) => (canvas: ProbeCanvas) => {
  const title = (id: string) => canvas.nodes.find((n) => n.id === id)?.title ?? "";
  return canvas.edges.find((e) => [title(e.source), title(e.target)].sort().join() === [a, b].sort().join())?.box;
};

async function expectSelected(page: Page, title: string): Promise<void> {
  const row = page.locator("[data-node-item]").getByRole("button", { name: title, exact: true });
  await expect(row, `the click selects ${title}, which is under the pointer`).toHaveAttribute("aria-pressed", "true");
}

test.describe("the Canvas pane when its content does not fit", () => {
  for (const { mode, size } of [
    { mode: "tree", size: DEFAULT },
    { mode: "tree", size: SMALL },
    { mode: "graph", size: SMALL },
  ] as const) {
    test(`the wheel over the legend and controls reaches everything in ${mode} mode at ${size.width}x${size.height}`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, size, async () => {
        await openMode(app, mode);
        await atRest(page);
        const over = () => pointOverControls(page);
        await wheelIntoView(page, "the canvas", stage(page), over);
        if (mode === "tree") {
          const outline = pane(page).getByRole("tree", { name: "Tree outline" });
          await wheelIntoView(page, "the Outline", outline, over);
          // The Outline is a list with its own scroll, so its last row is reached with the pointer over it.
          await wheelIntoView(page, "the last Outline row", outline.getByRole("treeitem").last(), async () => {
            const box = (await outline.boundingBox())!;
            return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
          });
        }
        await wheelIntoView(page, "the heading", heading(page), over);

        // Sideways it never moves.
        const { left } = await placeOf(heading(page));
        const { x, y } = await over();
        await page.mouse.move(x, y);
        await page.mouse.wheel(300, 0);
        await atRest(page);
        expect((await placeOf(heading(page))).left, "the pane does not scroll sideways").toBeCloseTo(left, 0);
      });
    });
  }

  for (const mode of ["graph", "tree"] as const) {
    test(`the wheel over the canvas zooms it and leaves the pane where it is in ${mode} mode`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, SMALL, async () => {
        await openMode(app, mode);
        await atRest(page);
        const before = { zoom: (await readCanvas(page, mode))!.zoom, top: (await placeOf(heading(page))).top };
        const at = await placeOf(stage(page));
        const box = (await stage(page).boundingBox())!;
        await page.mouse.move(box.x + box.width / 2, (at.top + Math.min(at.bottom, at.to)) / 2);
        // Down: the way the pane still has room to scroll.
        for (let i = 0; i < 3; i++) await page.mouse.wheel(0, 100);
        await atRest(page);
        expect((await readCanvas(page, mode))!.zoom, "the canvas zooms out").toBeLessThan(before.zoom);
        expect((await placeOf(heading(page))).top, "the pane does not scroll").toBeCloseTo(before.top, 0);
      });
    });

    test(`after scrolling the pane, a click on the canvas selects the Node under the pointer in ${mode} mode`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, SMALL, async () => {
        await openMode(app, mode);
        await atRest(page);
        // The pointer crosses the canvas first, so the canvas has already looked up where it is.
        const box = (await stage(page).boundingBox())!;
        await page.mouse.move(box.x + box.width / 2, box.y + 20);
        await wheelIntoView(page, "the canvas", stage(page), () => pointOverControls(page));
        const title = mode === "graph" ? "Lord Mire" : "Khazan";
        await clickDrawn(page, mode, title, nodeBox(title));
        await expectSelected(page, title);
      });
    });
  }
});

test.describe("the Edge bar above a canvas at its smallest height", () => {
  // Sizes at which the canvas is at its smallest and is in the window both with and without the bar: opening the bar
  // then moves the canvas and neither resizes nor scrolls it.
  for (const { mode, size, first, second, node } of [
    { mode: "tree", size: { width: 1920, height: 800 }, first: ["Northmarch", "Eldermarch"], second: ["Khazan", "Northmarch"], node: "Khazan" },
    { mode: "graph", size: { width: 1920, height: 520 }, first: ["King Aldric", "Ashford"], second: ["King Aldric", "The Far Isles"], node: "Khazan" },
  ] as const) {
    test(`clicks still land on what is under the pointer after it opens and closes in ${mode} mode`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, size, async () => {
        await openMode(app, mode);
        const bar = page.getByRole("region", { name: "Selected Edge" });
        const place = async () => (await stage(page).boundingBox())!;
        await atRest(page);
        const closed = await place();
        await clickDrawn(page, mode, `the Edge ${first.join(" to ")}`, edgeBox(first));
        for (const title of first) await expect(bar).toContainText(title);
        await expect(bar.getByRole("button", { name: "Reverse direction" })).toBeVisible();
        await atRest(page);
        const opened = await place();
        expect(opened.y - closed.y, "the bar pushes the canvas down").toBeGreaterThan(20);
        expect(opened.height, "the canvas keeps its size").toBeCloseTo(closed.height, 0);

        await clickDrawn(page, mode, `the Edge ${second.join(" to ")}`, edgeBox(second));
        for (const title of second) await expect(bar, "the click selects the Edge under the pointer").toContainText(title);

        const close = (await bar.getByRole("button", { name: "Close Edge" }).boundingBox())!;
        await page.mouse.click(close.x + close.width / 2, close.y + close.height / 2);
        await expect(bar).toBeHidden();
        await clickDrawn(page, mode, node, nodeBox(node));
        await expectSelected(page, node);
      });
    });
  }
});

test.describe("the Canvas pane when everything fits", () => {
  for (const mode of ["graph", "tree"] as const) {
    test(`there is nothing to scroll and the canvas fills the pane in ${mode} mode at 1920x1040`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, LARGE, async () => {
        await openMode(app, mode);
        await atRest(page);
        const { top } = await placeOf(heading(page));
        const { x, y } = await pointOverControls(page);
        await page.mouse.move(x, y);
        await page.mouse.wheel(0, 300);
        await atRest(page);
        expect((await placeOf(heading(page))).top, "the wheel does not move the pane").toBeCloseTo(top, 0);

        const room = await pane(page).evaluate((el) => {
          const style = getComputedStyle(el);
          return {
            extra: el.scrollHeight - el.clientHeight,
            // The canvas pane's width without a scrollbar, and the bottom of the room for its content.
            scrollbar: (el as HTMLElement).offsetWidth - el.clientWidth,
            bottom: el.getBoundingClientRect().bottom - parseFloat(style.paddingBottom),
          };
        });
        expect(room, "no scrollbar and nothing below the pane").toMatchObject({ extra: 0, scrollbar: 0 });
        const last = mode === "graph" ? stage(page) : pane(page).getByRole("region", { name: "Outline" });
        expect((await placeOf(last)).bottom, "the content ends at the bottom of the pane").toBeCloseTo(room.bottom, 0);
        expect((await stage(page).boundingBox())!.height, "the canvas takes the spare height").toBeGreaterThan(400);
      });
    });
  }
});
