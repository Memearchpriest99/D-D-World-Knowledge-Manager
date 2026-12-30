import type { Page } from "@playwright/test";
import { test, expect, openSeededWorld } from "./harness";
import { pointOnCanvas, readCanvas, selectNode } from "./helpers";
import { labelProblems } from "./lib/geometry";

const SOURCE = { type: "source", description: "src/EgoGraph.tsx" };

test.describe("graph mode", () => {
  test("the canvas asks for a Node until one is selected", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    await expect(app.page.getByText("Select a Node to explore its connections")).toBeVisible();
  });

  test("with 40 or fewer Edges, no Predicate label overlaps a Node or another label, and all lie inside the canvas", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    await selectNode(app.page, "King Aldric");
    await expect
      .poll(async () => (await readCanvas(app.page, "graph"))?.nodes.some((n) => n.title === "King Aldric" && n.classes.includes("focus")) ?? false)
      .toBe(true);
    const canvas = await readCanvas(app.page, "graph");
    expect(canvas).not.toBeNull();
    expect(canvas!.edges.every((e) => e.labelBox !== null), "every Edge of a view this small shows its Predicate").toBe(true);
    expect(labelProblems(canvas!)).toEqual([]);
  });

  test("the canvas controls are the same icon buttons in Graph and Tree, with no Reset", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await selectNode(page, "King Aldric");
    const controls = page.getByRole("group", { name: "Canvas controls" });
    const expectControls = async () => {
      await expect(controls.getByRole("button")).toHaveCount(3);
      for (const name of ["Fit", "Zoom in", "Zoom out"]) {
        const button = controls.getByRole("button", { name, exact: true });
        await expect(button).toBeVisible();
        await expect(button).toHaveAttribute("title", /.+/);
      }
      await expect(page.getByRole("button", { name: /reset/i })).toHaveCount(0);
    };
    await expectControls();

    // Keyboard focus shows the same 2px ring as every other control.
    await controls.getByRole("button", { name: "Zoom in", exact: true }).focus();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    const outline = await controls.getByRole("button", { name: "Zoom in", exact: true }).evaluate((el) => {
      const style = getComputedStyle(el);
      return { style: style.outlineStyle, width: style.outlineWidth };
    });
    expect(outline).toEqual({ style: "solid", width: "2px" });

    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await expectControls();
    await page.getByRole("radio", { name: "Graph", exact: true }).click();
    await expectControls();
  });

  test("the hop switcher moves with the arrow keys and validates a custom hop count", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await selectNode(page, "King Aldric");
    const radio = (name: string) => page.getByRole("radio", { name, exact: true });
    await radio("1").focus();
    await page.keyboard.press("ArrowRight");
    await expect(radio("2")).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press("End");
    await expect(radio("All")).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press("Home");
    await expect(radio("1")).toHaveAttribute("aria-checked", "true");

    await expect(page.getByRole("button", { name: "+N", exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: "More depths", exact: true }).click();
    const input = page.getByLabel("Hops (1 to 20)");
    await expect(input).toBeFocused();
    await input.fill("0");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("alert").filter({ hasText: /1 (and|to) 20/ })).toBeVisible();
    await expect(page.getByRole("button", { name: "Remove the 0-hop button" })).toHaveCount(0);

    await input.fill("4");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("button", { name: "Remove the 4-hop button" })).toBeVisible();
    await expect(radio("4")).toHaveAttribute("aria-checked", "true");
  });

  test("a saved custom hop button is still there after the app is relaunched", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await selectNode(page, "King Aldric");
    await page.getByRole("button", { name: "More depths", exact: true }).click();
    await page.getByLabel("Hops (1 to 20)").fill("4");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("button", { name: "Remove the 4-hop button" })).toBeVisible();

    // A real relaunch: the app process ends and a new one opens the same World file, so nothing in memory carries over.
    await app.relaunch();
    await openSeededWorld(app);
    await selectNode(app.page, "King Aldric");
    await expect(app.page.getByRole("button", { name: "Remove the 4-hop button" })).toBeVisible();
    await expect(app.page.getByRole("radio", { name: "4", exact: true })).toBeVisible();
  });

  test("dragging a Node moves it, and the Edges on it follow", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.animating ?? true).toBe(false);
    const before = (await readCanvas(page, "graph"))!;
    const moved = before.nodes.find((n) => !n.classes.includes("focus"))!;
    const connected = before.edges.filter((e) => e.source === moved.id || e.target === moved.id);
    expect(connected.length).toBeGreaterThan(0);
    // Dragged towards the middle of the canvas, so the drag ends on the canvas at any window size.
    const drag = {
      x: (moved.box.x1 + moved.box.x2) / 2 < before.width / 2 ? 60 : -60,
      y: (moved.box.y1 + moved.box.y2) / 2 < before.height / 2 ? 40 : -40,
    };
    const { x, y } = await pointOnCanvas(page, "graph", (c) => c.nodes.find((n) => n.id === moved.id)?.box, drag);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + drag.x, y + drag.y, { steps: 10 });
    await page.mouse.up();
    await expect
      .poll(async () => {
        const node = (await readCanvas(page, "graph"))!.nodes.find((n) => n.id === moved.id)!;
        return Math.hypot(node.box.x1 - moved.box.x1, node.box.y1 - moved.box.y1);
      })
      .toBeGreaterThan(20);
    const after = (await readCanvas(page, "graph"))!;
    for (const edge of connected) {
      const follows = after.edges.find((e) => e.id === edge.id)!;
      expect(follows.box, `the Edge ${edge.label} follows its moved Node`).not.toEqual(edge.box);
    }
  });

  test("hovering a Node shows its title in a tooltip", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.animating ?? true).toBe(false);
    const canvas = (await readCanvas(page, "graph"))!;
    const neighbour = canvas.nodes.find((n) => !n.classes.includes("focus"))!;
    const { x, y } = await pointOnCanvas(page, "graph", (c) => c.nodes.find((n) => n.id === neighbour.id)?.box);
    await page.mouse.move(x - 5, y - 5);
    await page.mouse.move(x, y, { steps: 4 });
    await expect(page.getByRole("tooltip")).toContainText(neighbour.title);
  });
});

test.describe("graph mode with 600 Nodes", () => {
  test.use({ scenario: "large" });

  test("above 40 Edges the status says Predicates show on hover, and the labels are hidden", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    await selectNode(app.page, "Hub");
    // The first batch is at most 500 Nodes, so the Hub's 599 Edges arrive as 499 Edges to the first 499 spokes.
    await expect.poll(async () => (await readCanvas(app.page, "graph"))?.edges.length ?? 0).toBe(499);
    await expect(app.page.getByRole("status").filter({ hasText: /Predicates shown on hover because this view has 499 links/ })).toBeVisible();
    const canvas = await readCanvas(app.page, "graph");
    expect(canvas!.edges.every((e) => e.labelBox === null)).toBe(true);
  });

  test("Show more loads the next batch of Nodes with no duplicates", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await selectNode(page, "Hub");
    await page.getByRole("radio", { name: "All", exact: true }).click();
    // Laying out 600 Nodes at All takes longer than the default 5s when the whole suite runs at once (the other
    // specs share the machine), so this one wait gets a longer timeout; the assertion is unchanged.
    await expect(page.getByText("Showing 500 of 600")).toBeVisible({ timeout: 20_000 });
    await page.getByRole("button", { name: "Show more", exact: true }).click();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.length ?? 0).toBe(600);
    const ids = (await readCanvas(page, "graph"))!.nodes.map((n) => n.id);
    expect(new Set(ids).size).toBe(600);
  });
});

test.describe("graph mode semantic zoom", () => {
  // Eldermarch holds Northmarch, which holds Khazan, and so on down to Mire Keep: five containment levels.
  async function openAll(page: Page) {
    // Read when the canvas is built, so zoom and Fit apply at once.
    await page.emulateMedia({ reducedMotion: "reduce" });
    await selectNode(page, "Eldermarch");
    await page.getByRole("radio", { name: "All", exact: true }).click();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Mire Keep") ?? false).toBe(true);
  }
  const node = async (page: Page, title: string) => (await readCanvas(page, "graph"))!.nodes.find((n) => n.title === title)!;
  const foldedTitles = async (page: Page) =>
    (await readCanvas(page, "graph"))!.nodes.filter((n) => n.classes.includes("folded")).map((n) => n.title);
  const press = async (page: Page, name: "Zoom in" | "Zoom out", times: number) => {
    for (let i = 0; i < times; i++) await page.getByRole("button", { name, exact: true }).click();
  };

  test("opens expanded, folds children into their hub as it zooms out, and unfolds as it zooms in", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await openAll(page);
    expect(await foldedTitles(page)).toEqual([]);
    const before = (await node(page, "Lord Mire")).box;

    // Two steps out (0.64 of the fitted zoom) fold the deepest level only.
    await press(page, "Zoom out", 2);
    await expect.poll(async () => foldedTitles(page)).toEqual(["Mire Keep"]);
    expect((await node(page, "Lord Mire")).label).toBe("Lord Mire\n(+1 inside)");

    await press(page, "Zoom in", 2);
    await expect.poll(async () => foldedTitles(page)).toEqual([]);
    const after = (await node(page, "Lord Mire")).box;
    expect(after.x1).toBeCloseTo(before.x1, 0);
    expect(after.y1).toBeCloseTo(before.y1, 0);
  });

  test("zoomed far out only top-level hubs are left, joined by plain lines, and Fit expands again", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await openAll(page);
    await press(page, "Zoom out", 8);
    await expect.poll(async () => (await node(page, "Eldermarch")).label).toBe("Eldermarch\n(+8 inside)");
    const canvas = (await readCanvas(page, "graph"))!;
    expect(await foldedTitles(page)).toContain("Northmarch");
    // Sable Isle folds under its first container, so its second one is joined to the hub by a plain line.
    const shrine = canvas.nodes.find((n) => n.title === "Wandering Shrine")!;
    const hub = canvas.nodes.find((n) => n.title === "Eldermarch")!;
    const line = canvas.edges.find((e) => e.classes.includes("fold-line") && [e.source, e.target].sort().join() === [shrine.id, hub.id].sort().join());
    expect(line?.label).toBe("");

    await page.getByRole("button", { name: "Fit", exact: true }).click();
    await expect.poll(async () => foldedTitles(page)).toEqual([]);
    expect((await readCanvas(page, "graph"))!.edges.some((e) => e.classes.includes("fold-line"))).toBe(false);
  });
});
