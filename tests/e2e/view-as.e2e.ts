// "View as" (ADR 0028, ticket 02) in Graph mode: the picker defaults to DM (everything), viewing as an Audience hides what it
// does not know, the N hidden chip returns to everything in one click, and Ghosted keeps those Nodes and marks them. A
// secret Node goes with its Edges, the card hides what the Audience does not know, and so does the Timeline (ADR 0034).
import { test, expect, openSeededWorld } from "./harness";
import { addLabel, readCanvas, selectNode } from "./helpers";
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

test.describe("View as and what is secret", () => {
  const SECRET_SOURCE = { type: "source", description: "src/secretNodes.ts" };

  test("a secret Node is gone for an Audience not on its list, and there for one that is", { annotation: SECRET_SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Market");
    await addLabel(page, "Secret");
    await selectNode(page, "Aldric");
    await expect.poll(() => titles(page)).toContain("Market");

    await viewAsSelect(page).selectOption({ label: "Aldric" });

    // Harbour and `rules` as before, and now Market with `trades at`, an Edge that everyone knows.
    await expect(viewAs(page).getByRole("button", { name: "4 hidden" })).toBeVisible();
    await expect.poll(() => titles(page)).toEqual(["Aldric"]);
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect
      .poll(async () => (await readCanvas(page, "graph"))?.nodes.find((n) => n.title === "Market")?.classes ?? [])
      .toContain("as-of-ghost");
    await viewAs(page).getByRole("radio", { name: "Hidden", exact: true }).check();

    // Focused on it, the canvas and the card both say only that the Audience does not know it.
    await selectNode(page, "Market");
    await expect(page.getByText("Aldric does not know this Node.")).toHaveCount(2);
    await expect(page.locator("#index-card")).toHaveCount(0);

    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    const known = page.getByRole("region", { name: "Who knows this Node", exact: true });
    await known.getByRole("checkbox", { name: "Aldric knows this Node", exact: true }).click();
    await expect(known.locator("p.known-by-summary")).toHaveText("Known by Aldric.");
    await selectNode(page, "Aldric");
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(viewAs(page).getByRole("button", { name: "2 hidden" })).toBeVisible();
    await expect.poll(() => titles(page)).toContain("Market");
  });

  test("the card hides secrets the Audience does not know and every Known by list, and an edit deletes none", { annotation: SECRET_SOURCE }, async ({ app }) => {
    const page = app.page;
    const secrets = page.locator("details.card-secrets");
    const box = (n: number) => secrets.getByRole("textbox", { name: `Secret ${n}`, exact: true });
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await secrets.locator("summary").click();
    const add = secrets.getByRole("button", { name: "Add Secret", exact: true });
    await add.click();
    await box(1).fill("He is a changeling.");
    await add.click();
    await box(2).fill("He gambles.");
    await secrets.getByRole("checkbox", { name: "Market knows secret 2", exact: true }).click();
    await selectNode(page, "Market");
    await selectNode(page, "Aldric");

    await viewAsSelect(page).selectOption({ label: "Market" });

    await secrets.locator("summary").click();
    await expect(box(1)).toHaveValue("He gambles.");
    await expect(box(2)).toHaveCount(0);
    const card = page.locator("#index-card");
    await expect(card.getByRole("group", { name: "Known by", exact: true })).toHaveCount(0);
    await expect(card).not.toContainText("Known by");
    // The save of this edit sends the whole list, so the secret that is out of sight has to be in it.
    await card.getByLabel("Hook", { exact: true }).fill("A tired lord.");
    await selectNode(page, "Market");
    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    await selectNode(page, "Aldric");
    await expect(card.getByLabel("Hook", { exact: true })).toHaveValue("A tired lord.");
    await secrets.locator("summary").click();
    await expect(box(1)).toHaveValue("He is a changeling.");
    await expect(box(2)).toHaveValue("He gambles.");
  });
});

test.describe("View as on the Timeline", () => {
  test.use({ scenario: "calendar" });

  test("a secret Event the Audience does not know is on neither the axis nor the tray", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    for (const title of ["Herald", "Unsung Feast"]) {
      await selectNode(page, title);
      await addLabel(page, "Secret");
    }
    await page.getByRole("radiogroup", { name: "View mode", exact: true }).getByRole("radio", { name: "Timeline", exact: true }).click();
    const timeline = page.getByRole("region", { name: "Timeline", exact: true });
    // The DM sees both, marked.
    await expect(timeline.getByRole("button", { name: "2 Nodes: Coronation, Herald (secret)", exact: true })).toBeVisible();

    // The Timeline cannot fade a Node, so it leaves them out whichever way the canvas treats what is hidden.
    for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
      await viewAs(page).getByRole("radio", { name: choice, exact: true }).check();
      await viewAsSelect(page).selectOption({ label: "Aldric" });
      await expect(timeline.getByRole("button", { name: "Coronation", exact: true })).toBeVisible();
      await expect(timeline.getByRole("button", { name: /Herald/ })).toHaveCount(0);
      await expect(timeline.getByRole("button", { name: "Unplaced (0)", exact: true })).toBeVisible();
      await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    }
  });
});
