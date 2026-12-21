// "View as" (ADR 0028, ticket 02) in Graph mode: the picker defaults to DM (everything), viewing as an Audience hides what it
// does not know, the N hidden chip returns to everything in one click, and Ghosted keeps those Nodes and marks them.
import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/ViewAsPicker.tsx" };

test.use({ scenario: "audiences" });

function viewAs(page: Page) {
  return page.getByRole("group", { name: "View as", exact: true });
}

function viewAsSelect(page: Page) {
  return viewAs(page).getByRole("combobox", { name: /^View as/ });
}

async function titles(page: Page): Promise<string[]> {
  return ((await readCanvas(page, "graph"))?.nodes ?? []).map((n) => n.title);
}

test.describe("View as in Graph mode", () => {
  test("the picker is shown and defaults to DM (everything), which shows every Node", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await expect(viewAs(page)).toBeVisible();
    await expect(viewAsSelect(page)).toHaveValue("");
    await expect.poll(async () => (await titles(page)).includes("Harbour")).toBe(true);
  });

  test("viewing as Aldric hides the Edge and Node the Cult alone knows", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await viewAsSelect(page).selectOption({ label: "Aldric" });

    await expect.poll(async () => (await titles(page)).includes("Harbour")).toBe(false);
    expect(await titles(page)).toContain("Market");
    // Two things are left out: the `rules` Edge and Harbour, which only that Edge reaches.
    await expect(viewAs(page).getByRole("button", { name: "2 hidden" })).toBeVisible();
  });

  test("the N hidden chip returns to everything in one click", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect.poll(async () => (await titles(page)).includes("Harbour")).toBe(false);

    await viewAs(page).getByRole("button", { name: "2 hidden" }).click();

    await expect(viewAsSelect(page)).toHaveValue("");
    await expect.poll(async () => (await titles(page)).includes("Harbour")).toBe(true);
    await expect(viewAs(page).getByRole("button", { name: /hidden$/ })).toHaveCount(0);
  });

  test("Ghosted keeps the hidden Node on the canvas and marks it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();

    await expect.poll(async () => (await titles(page)).includes("Harbour")).toBe(true);
    const harbour = (await readCanvas(page, "graph"))!.nodes.find((n) => n.title === "Harbour")!;
    expect(harbour.classes).toContain("as-of-ghost");
    expect((await titles(page)).includes("Market")).toBe(true);
  });
});

test.describe("View as in Tree mode", () => {
  // Tree mode draws containment only, so it needs the containment seed (not the Graph-mode `audiences` World).
  test.use({ scenario: "audiences-tree" });

  test("viewing as Aldric in Tree mode leaves out the Harbour the Cult alone reaches", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    // The default range is one level, which shows only the roots; All shows the whole forest (as tree.e2e.ts does).
    await page.getByRole("radio", { name: "All", exact: true }).click();
    await expect.poll(async () => ((await readCanvas(page, "tree"))?.nodes ?? []).length).toBeGreaterThan(3);

    await viewAsSelect(page).selectOption({ label: "Aldric" });

    await expect
      .poll(async () => ((await readCanvas(page, "tree"))?.nodes ?? []).map((n) => n.title).includes("Harbour"))
      .toBe(false);
    await expect(viewAs(page).getByRole("button", { name: /hidden$/ })).toBeVisible();
  });
});
