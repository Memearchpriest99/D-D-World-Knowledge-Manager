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

  test("a second container and a redundant shortcut are both drawn", { annotation: SOURCE }, async ({ app }) => {
    const canvas = await readCanvas(app.page, "tree");
    const id = (title: string) => canvas!.nodes.find((n) => n.title === title)!.id;
    const linked = (a: string, b: string) =>
      canvas!.edges.some((e) => (e.source === id(a) && e.target === id(b)) || (e.source === id(b) && e.target === id(a)));
    expect(linked("Port Vell", "Khazan"), "Port Vell in Khazan").toBe(true);
    expect(linked("Port Vell", "Southreach"), "Port Vell in its second container").toBe(true);
    expect(linked("Ashford", "Eldermarch"), "the redundant shortcut").toBe(true);
  });

  test("the Tiers dialog lists the Tiers from the top down", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await page.getByRole("button", { name: "Tiers", exact: true }).click();
    const dialog = page.locator('[aria-labelledby="tier-settings-title"]');
    await expect(dialog).toBeVisible();
    const text = await dialog.innerText();
    const order = ["World", "Planet", "Continent", "Country/Kingdom", "City", "Town/Village", "Dungeon/POI"].map((n) => text.indexOf(n));
    expect(order.every((i) => i >= 0)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(text).toContain("Labels in no Tier");
  });
});
