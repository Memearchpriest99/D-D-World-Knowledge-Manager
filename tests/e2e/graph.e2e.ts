import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";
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

    await page.getByRole("button", { name: "+N, add a custom hop button" }).click();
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
    await expect(page.getByText("Showing 500 of 600")).toBeVisible();
    await page.getByRole("button", { name: "Show more", exact: true }).click();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.length ?? 0).toBe(600);
    const ids = (await readCanvas(page, "graph"))!.nodes.map((n) => n.id);
    expect(new Set(ids).size).toBe(600);
  });
});
