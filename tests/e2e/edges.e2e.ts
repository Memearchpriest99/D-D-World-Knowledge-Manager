import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/EgoGraph.tsx" };

test.describe("filters, Time State and the Edge action bar", () => {
  test("Show past hides past Edges until it is ticked", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    // "allied with The Far Isles" is past, so with Show past off the Far Isles are not in view.
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Lord Mire") ?? false).toBe(true);
    expect((await readCanvas(page, "graph"))!.nodes.some((n) => n.title === "The Far Isles")).toBe(false);
    await page.getByLabel("Show past").check();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "The Far Isles") ?? false).toBe(true);
    const past = (await readCanvas(page, "graph"))!.edges.filter((e) => e.label.includes("(past)"));
    expect(past.length).toBeGreaterThan(0);
  });

  test("changing Time State in the Edges list refreshes the canvas", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    const row = page.locator('section[aria-label="Edges"] li', { hasText: "funds" });
    await row.getByLabel(/^Time State for edge/).selectOption("past");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.edges.some((e) => e.label.includes("funds")) ?? true).toBe(false);
    await row.getByLabel(/^Time State for edge/).selectOption("current");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.edges.some((e) => e.label.includes("funds")) ?? false).toBe(true);
  });

  test("tapping an Edge on the canvas opens the action bar, and Close hides it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.edges.length ?? 0).toBeGreaterThan(0);
    const canvas = await readCanvas(page, "graph");
    const funds = canvas!.edges.find((e) => e.label.includes("funds"))!;
    const surface = await page.locator(".graph-canvas").first().boundingBox();
    const x = surface!.x + (funds.box.x1 + funds.box.x2) / 2;
    const y = surface!.y + (funds.box.y1 + funds.box.y2) / 2;
    await page.mouse.click(x, y);
    const bar = page.getByRole("region", { name: "Selected Edge" });
    await expect(bar).toBeVisible();
    await expect(bar).toContainText("funds");
    await bar.getByRole("button", { name: /^Close/ }).click();
    await expect(bar).toHaveCount(0);
  });
});

test.describe("Certainty on the Edge bar", () => {
  test("the Certainty control switches canon and rumor, and the canvas Edge follows", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    // Rumored Edges are hidden until "Show rumors" is ticked; the Edge must stay on the canvas to be checked.
    await page.getByLabel("Show rumors").check();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.edges.length ?? 0).toBeGreaterThan(0);
    const canvas = await readCanvas(page, "graph");
    const funds = canvas!.edges.find((e) => e.label.includes("funds"))!;
    expect(funds.classes).not.toContain("rumor");
    const surface = await page.locator(".graph-canvas").first().boundingBox();
    await page.mouse.click(surface!.x + (funds.box.x1 + funds.box.x2) / 2, surface!.y + (funds.box.y1 + funds.box.y2) / 2);

    const bar = page.getByRole("region", { name: "Selected Edge" });
    await expect(bar).toBeVisible();
    const certainty = bar.getByLabel(/^Certainty for edge/);
    await expect(certainty).toHaveValue("canon");

    const fundsEdge = async () => (await readCanvas(page, "graph"))!.edges.find((e) => e.label.includes("funds"))!;
    await certainty.selectOption("rumor");
    await expect(certainty).toHaveValue("rumor");
    await expect.poll(async () => (await fundsEdge()).classes).toContain("rumor");
    expect((await fundsEdge()).label).toContain("?");

    await certainty.selectOption("canon");
    await expect(certainty).toHaveValue("canon");
    await expect.poll(async () => (await fundsEdge()).classes).not.toContain("rumor");
    expect((await fundsEdge()).label).not.toContain("?");
  });
});
