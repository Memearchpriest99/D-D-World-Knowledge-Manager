// The Canvas pane at window sizes its content does and does not fit. Every scroll and click here is a real mouse step at
// a point already in the window: Playwright's click(), scrollIntoViewIfNeeded() and pointOnCanvas() scroll by script,
// which also moves a pane no person can scroll, and would hide the bug these tests are for.
import type { Locator, Page } from "@playwright/test";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { readCanvas, selectNode } from "./helpers";
import type { Box, Point, ProbeCanvas } from "./lib/geometry";

const SOURCE = { type: "source", description: "src/styles.css (.pane-canvas), src/EgoGraph.tsx, src/TreeMode.tsx, src/canvasPlacement.ts" };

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
/** The last thing in the pane: the canvas, or the Outline below it in Tree mode. */
const lastContent = (page: Page, mode: Mode) => (mode === "graph" ? stage(page) : pane(page).getByRole("region", { name: "Outline" }));

/** Opens the World in a mode with a drawn canvas: Khazan and its four neighbours, or every containment Node. Called at the tested
 * size, since the drawing is fitted to the canvas when it is made and not again when the window changes. */
async function openMode(app: AppSession, mode: Mode): Promise<void> {
  const page = app.page;
  await openSeededWorld(app);
  if (mode === "graph") {
    await selectNode(page, "Khazan");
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
    for (const part of el.querySelectorAll(".graph-legend, [aria-label='Canvas controls'], .timeline-toolbar, .graph-toolbar, .tree-outline-section h3")) {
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

/** The bottom of the pane's room for content: its own bottom edge less its padding. */
const roomBottom = (page: Page) =>
  pane(page).evaluate((el) => el.getBoundingClientRect().bottom - parseFloat(getComputedStyle(el).paddingBottom));

/** Turns the wheel over the legend and controls until the pane stops, then checks that the last thing in it ends where
 * the pane's bottom padding starts. */
async function expectPaddingBelow(page: Page, last: Locator): Promise<void> {
  for (let before = NaN, now = (await placeOf(last)).bottom; now !== before; ) {
    before = now;
    const { x, y } = await pointOverControls(page);
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, 100);
    await atRest(page);
    now = (await placeOf(last)).bottom;
  }
  const gap = (await placeOf(last)).bottom - (await roomBottom(page));
  expect(Math.abs(gap), `scrolled to its end, the pane shows its bottom padding (off by ${gap.toFixed(1)} px)`).toBeLessThanOrEqual(1);
}

/** Sideways the pane never moves. */
async function expectNoSidewaysScroll(page: Page): Promise<void> {
  const { left } = await placeOf(heading(page));
  const { x, y } = await pointOverControls(page);
  await page.mouse.move(x, y);
  await page.mouse.wheel(300, 0);
  await atRest(page);
  expect((await placeOf(heading(page))).left, "the pane does not scroll sideways").toBeCloseTo(left, 0);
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

/** Clicks a canvas element where it is drawn, with no scrolling, and returns where that was. */
async function clickDrawn(page: Page, mode: Mode, name: string, find: (canvas: ProbeCanvas) => Box | undefined): Promise<Point> {
  await expect.poll(async () => (await readCanvas(page, mode))?.animating ?? true).toBe(false);
  await atRest(page);
  const box = find((await readCanvas(page, mode))!);
  if (!box) throw new Error(`The ${mode} canvas does not draw ${name}.`);
  const at = await visiblePoint(page, box);
  if (!at) throw new Error(`${name} is drawn outside the window, so a person could not click it.`);
  await page.mouse.click(at.x, at.y);
  return at;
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
        await expectPaddingBelow(page, lastContent(page, mode));
        await wheelIntoView(page, "the heading", heading(page), over);
        await expectNoSidewaysScroll(page);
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

const edgeBar = (page: Page) => page.getByRole("region", { name: "Selected Edge" });

/** Clicks an Edge and waits for its bar, which pushes the canvas down and does not resize it. The pointer stays where it
 * clicked. Returns that point. */
async function openEdgeBar(page: Page, mode: Mode, ends: readonly [string, string]): Promise<Point> {
  const place = async () => (await stage(page).boundingBox())!;
  await atRest(page);
  const closed = await place();
  const at = await clickDrawn(page, mode, `the Edge ${ends.join(" to ")}`, edgeBox(ends));
  for (const title of ends) await expect(edgeBar(page)).toContainText(title);
  await expect(edgeBar(page).getByRole("button", { name: "Reverse direction" })).toBeVisible();
  await atRest(page);
  const opened = await place();
  expect(opened.y - closed.y, "the bar pushes the canvas down").toBeGreaterThan(20);
  expect(opened.height, "the canvas keeps its size").toBeCloseTo(closed.height, 0);
  return at;
}

/** How many times larger a wheel step is when it reaches the page than the test sent it: the display scale of Windows. The step
 * that measures it is kept from the canvas. */
async function wheelScale(page: Page): Promise<number> {
  const got = page.evaluate(
    () =>
      new Promise<number>((done) => {
        const take = (e: WheelEvent) => {
          e.stopImmediatePropagation();
          e.preventDefault();
          done(e.deltaY);
        };
        addEventListener("wheel", take, { capture: true, once: true, passive: false });
      }),
  );
  await page.evaluate(() => undefined);
  await page.mouse.wheel(0, 4);
  return (await got) / 4;
}

/** The place on the drawing under a page point, in the drawing's own units, and where a place is on the page. */
async function drawingAt(page: Page, mode: Mode) {
  const { zoom, pan } = (await readCanvas(page, mode))!;
  const box = (await stage(page).locator(".graph-canvas").boundingBox())!;
  return {
    zoom,
    under: (p: Point): Point => ({ x: (p.x - box.x - pan.x) / zoom, y: (p.y - box.y - pan.y) / zoom }),
    onPage: (d: Point): Point => ({ x: d.x * zoom + pan.x + box.x, y: d.y * zoom + pan.y + box.y }),
  };
}

test.describe("the Canvas pane in Timeline mode", () => {
  test.use({ scenario: "calendar-eras" });

  test(`the wheel over the controls reaches everything at ${SMALL.width}x${SMALL.height}`, { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await atSize(page, SMALL, async () => {
      await openSeededWorld(app);
      await page.getByRole("radio", { name: "Timeline", exact: true }).click();
      const timeline = pane(page).getByRole("region", { name: "Timeline", exact: true });
      const axis = timeline.locator(".timeline-scroll");
      await expect(axis).toBeVisible();
      await atRest(page);
      await wheelIntoView(page, "the axis", axis, () => pointOverControls(page));
      await expectPaddingBelow(page, timeline);
      await wheelIntoView(page, "the heading", heading(page), () => pointOverControls(page));
      await expectNoSidewaysScroll(page);
    });
  });
});

test.describe("the Edge bar above a canvas at its smallest height", () => {
  // Sizes at which the canvas is at its smallest and is in the window both with and without the bar: opening the bar
  // then moves the canvas and neither resizes nor scrolls it.
  for (const { mode, size, first, second, node, low } of [
    { mode: "tree", size: { width: 1920, height: 800 }, first: ["Northmarch", "Eldermarch"], second: ["Khazan", "Northmarch"], node: "Khazan", low: ["Lord Mire", "Ashford"] },
    { mode: "graph", size: { width: 1920, height: 520 }, first: ["Khazan", "Ashford"], second: ["Khazan", "Lord Mire"], node: "Northmarch", low: ["Khazan", "Ashford"] },
  ] as const) {
    test(`clicks still land on what is under the pointer after it opens and closes in ${mode} mode`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, size, async () => {
        await openMode(app, mode);
        const bar = edgeBar(page);
        await openEdgeBar(page, mode, first);

        await clickDrawn(page, mode, `the Edge ${second.join(" to ")}`, edgeBox(second));
        for (const title of second) await expect(bar, "the click selects the Edge under the pointer").toContainText(title);

        const close = (await bar.getByRole("button", { name: "Close Edge" }).boundingBox())!;
        await page.mouse.click(close.x + close.width / 2, close.y + close.height / 2);
        await expect(bar).toBeHidden();
        await clickDrawn(page, mode, node, nodeBox(node));
        await expectSelected(page, node);
      });
    });

    // `low` is an Edge far enough down that the pointer is still over the canvas after the bar has pushed it down.
    test(`the first wheel step after it opens zooms around the pointer in ${mode} mode`, { annotation: SOURCE }, async ({ app }) => {
      const page = app.page;
      await atSize(page, size, async () => {
        await openMode(app, mode);
        await atRest(page);
        // Cytoscape measures the wheel on its first four steps and barely zooms on them. Small steps in and out take it
        // past that and leave the zoom as it was, so the step under test is a large one. A step reaches the page multiplied by
        // the display scale of Windows, and from 5 up Cytoscape takes it for a notched wheel: the steps are divided by it.
        const box = (await stage(page).boundingBox())!;
        await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
        const scale = await wheelScale(page);
        for (const step of [3, -3, 3, -3, 3, -3]) await page.mouse.wheel(0, step / scale);

        const pointer = await openEdgeBar(page, mode, low);
        const overCanvas = await stage(page).evaluate((el, p) => el.contains(document.elementFromPoint(p.x, p.y)), pointer);
        expect(overCanvas, "the pointer is still over the canvas").toBe(true);

        // No mouse move before it: a move would tell the canvas where it now is.
        const before = await drawingAt(page, mode);
        const held = before.under(pointer);
        await page.mouse.wheel(0, -100 / scale);
        await atRest(page);
        const after = await drawingAt(page, mode);
        // Zooming in this far around a place one bar height off would move the drawing by half that height or more.
        expect(after.zoom / before.zoom, "the step zooms in by a good half").toBeGreaterThan(1.5);
        const now = after.onPage(held);
        const off = Math.hypot(now.x - pointer.x, now.y - pointer.y);
        expect(off, "how far (px) what was under the pointer moved from it").toBeLessThan(3);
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
          return { extra: el.scrollHeight - el.clientHeight, scrollbar: (el as HTMLElement).offsetWidth - el.clientWidth };
        });
        expect(room, "no scrollbar and nothing below the pane").toEqual({ extra: 0, scrollbar: 0 });
        const { bottom } = await placeOf(lastContent(page, mode));
        expect(bottom, "the content ends at the bottom of the pane").toBeCloseTo(await roomBottom(page), 0);
        expect((await stage(page).boundingBox())!.height, "the canvas takes the spare height").toBeGreaterThan(400);
      });
    });
  }
});
