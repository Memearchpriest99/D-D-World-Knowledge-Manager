import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/TreeMode.tsx" };

test.describe("tree mode", () => {
  test.beforeEach(async ({ app }) => {
    await openSeededWorld(app);
    await app.page.getByRole("radio", { name: "Tree", exact: true }).click();
    // The default range is one level, which shows only the roots; All shows the whole forest.
    await app.page.getByRole("radio", { name: "All", exact: true }).click();
    await expect.poll(async () => (await readCanvas(app.page, "tree"))?.nodes.length ?? 0).toBeGreaterThan(3);
  });

  test("every Node sits inside the band of its Tier, and the Tier tags show", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const canvas = await readCanvas(page, "tree");
    const placed = canvas!.nodes.filter((n) => n.band !== null);
    expect(placed.length).toBeGreaterThan(0);
    const bands = await page.locator(".tree-band").evaluateAll((els) =>
      els.map((el) => {
        const r = el.getBoundingClientRect();
        return { top: r.top, bottom: r.bottom };
      }),
    );
    const stage = await page.getByTestId("tree-canvas").boundingBox();
    expect(stage).not.toBeNull();
    const misplaced: string[] = [];
    for (const node of placed) {
      const band = bands[node.band as number];
      if (!band) {
        misplaced.push(`${node.title} has no band ${node.band}`);
        continue;
      }
      const centreY = stage!.y + (node.box.y1 + node.box.y2) / 2;
      if (centreY < band.top || centreY > band.bottom) {
        misplaced.push(`${node.title} (centre ${centreY.toFixed(1)}) is outside band ${node.band} [${band.top.toFixed(1)}, ${band.bottom.toFixed(1)}]`);
      }
    }
    expect(misplaced).toEqual([]);
    await expect(page.locator(".tree-tag", { hasText: "Planet" }).first()).toBeVisible();
    await expect(page.locator(".tree-tag", { hasText: "City" }).first()).toBeVisible();
  });

  test("Show other links adds the non-containment links, and turning it off removes them", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const before = (await readCanvas(page, "tree"))!.edges.length;
    await page.getByLabel("Show other links").check();
    await expect.poll(async () => (await readCanvas(page, "tree"))?.edges.length ?? 0).toBeGreaterThan(before);
    await page.getByLabel("Show other links").uncheck();
    await expect.poll(async () => (await readCanvas(page, "tree"))?.edges.length ?? 0).toBe(before);
  });

  test("the unplaced list selects its Node, and the Nodes list follows", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await page.getByRole("button", { name: /unplaced Node/ }).click();
    const list = page.getByRole("region", { name: "Unplaced Nodes" });
    await list.getByRole("button", { name: "The Lost Letter", exact: true }).click();
    await expect(page.locator("[data-node-item]").getByRole("button", { name: "The Lost Letter", exact: true })).toHaveAttribute("aria-pressed", "true");
  });

  test("selecting a Node in the outline selects it everywhere", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await selectNode(page, "Khazan");
    await expect(page.locator("[data-node-item]").getByRole("button", { name: "Khazan", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByRole("tree", { name: "Tree outline" })).toBeVisible();
  });
});

test.describe("tree mode structure", () => {
  test.beforeEach(async ({ app }) => {
    await openSeededWorld(app);
    await app.page.getByRole("radio", { name: "Tree", exact: true }).click();
    await app.page.getByRole("radio", { name: "All", exact: true }).click();
    await expect.poll(async () => (await readCanvas(app.page, "tree"))?.nodes.length ?? 0).toBeGreaterThan(3);
  });

  test("a Tier mismatch is flagged, and the root with no Tier sits in the top band", { annotation: SOURCE }, async ({ app }) => {
    const canvas = await readCanvas(app.page, "tree");
    const byTitle = (title: string) => canvas!.nodes.find((n) => n.title === title);
    expect(byTitle("Sable Isle")?.classes).toContain("mismatch");
    expect(byTitle("Eldermarch")?.classes).not.toContain("mismatch");
    await expect(app.page.locator(".tree-tag", { hasText: "No Tier" }).first()).toBeVisible();
    expect(byTitle("Wandering Shrine")?.band).toBe(0);
  });

  test("reversing a flagged backwards containment Edge from the Edge bar clears its Tier warning", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    // "Sable Isle located in Ashford" points a Planet into a City: the child is the higher Tier, so it is flagged.
    const canvas = await readCanvas(page, "tree");
    const sable = canvas!.nodes.find((n) => n.title === "Sable Isle")!;
    const ashford = canvas!.nodes.find((n) => n.title === "Ashford")!;
    expect(sable.classes).toContain("mismatch");
    const edge = canvas!.edges.find((e) => e.source === sable.id && e.target === ashford.id)!;
    expect(edge.label).toContain("located in");
    const stage = await page.getByTestId("tree-canvas").boundingBox();
    await page.mouse.click(stage!.x + (edge.box.x1 + edge.box.x2) / 2, stage!.y + (edge.box.y1 + edge.box.y2) / 2);

    const bar = page.getByRole("region", { name: "Selected Edge" });
    await expect(bar).toContainText("located in");
    await expect(bar).toContainText("Sable Isle");
    // Keyboard operable: the control takes focus and Enter runs it.
    const reverse = bar.getByRole("button", { name: "Reverse direction", exact: true });
    await reverse.focus();
    await page.keyboard.press("Enter");

    await expect(bar).toContainText("Ashford —located in→ Sable Isle");
    await expect.poll(async () => (await readCanvas(page, "tree"))?.nodes.find((n) => n.title === "Sable Isle")?.classes ?? []).not.toContain("mismatch");
    await expect(page.locator(".outline-warning")).toHaveCount(0);
  });

  test("an untiered container is drawn above its untiered child, in the same band", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    // Both have no Tier, so both sit in the No Tier band: the child takes a sub-row below its container.
    await selectNode(page, "Wandering Shrine");
    await page.locator("[data-node-item]").getByRole("button", { name: "Wandering Shrine", exact: true }).focus();
    await page.keyboard.press("Tab");
    const form = page.getByRole("form", { name: "New child of Wandering Shrine" });
    await form.getByLabel("Title").fill("Shrine Cellar");
    await form.getByLabel("Title").press("Enter");
    const find = async (title: string) => (await readCanvas(page, "tree"))?.nodes.find((n) => n.title === title);
    // Creating a child focuses it, and the tree holds only what the focus contains: go back to the container.
    await expect.poll(async () => (await find("Shrine Cellar"))?.band).toBe(0);
    await selectNode(page, "Wandering Shrine");
    await expect.poll(async () => [(await find("Wandering Shrine"))?.band, (await find("Shrine Cellar"))?.band]).toEqual([0, 0]);
    const shrine = (await find("Wandering Shrine"))!;
    const cellar = (await find("Shrine Cellar"))!;
    expect(shrine.band).toBe(0);
    expect(cellar.box.y1).toBeGreaterThan(shrine.box.y2);
    const band = (await page.locator(".tree-band").first().boundingBox())!;
    const stage = (await page.getByTestId("tree-canvas").boundingBox())!;
    expect(stage.y + (cellar.box.y1 + cellar.box.y2) / 2).toBeLessThan(band.y + band.height);
  });

  test("a second container and a redundant shortcut are both drawn", { annotation: SOURCE }, async ({ app }) => {
    const canvas = await readCanvas(app.page, "tree");
    const id = (title: string) => canvas!.nodes.find((n) => n.title === title)!.id;
    const linked = (a: string, b: string) =>
      canvas!.edges.some((e) => (e.source === id(a) && e.target === id(b)) || (e.source === id(b) && e.target === id(a)));
    expect(linked("Port Vell", "Khazan"), "Port Vell in Khazan").toBe(true);
    expect(linked("Port Vell", "Southreach"), "Port Vell in its second container").toBe(true);
    expect(linked("Ashford", "Eldermarch"), "the redundant shortcut").toBe(true);
  });
});
