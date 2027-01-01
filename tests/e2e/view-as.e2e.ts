// "View as" (ADR 0028, ticket 02) in Graph mode: the picker defaults to DM (everything), viewing as an Audience hides what it
// does not know, the N hidden chip returns to everything in one click, and Ghosted keeps those Nodes and marks them. A
// Node the Audience does not know goes with its Edges, the card hides what the Audience does not know, and so does the
// Timeline (ADR 0034). What is drawn says its level in words and style, for the DM and for an Audience alike, and nothing in
// View as says who else knows it (known-by ticket 14).
import { test, expect, openSeededWorld } from "./harness";
import { makeUnknown, nodeKnownBy, pointOnCanvas, readCanvas, selectNode, tapEdge } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/ViewAsPicker.tsx" };

const NODE_LEGEND = "Dotted outline, with the level in brackets: a Node not known to everyone";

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
    // The pointer rests on Harbour, so its tooltip is open when the View changes.
    const at = await pointOnCanvas(page, "graph", (c) => c.nodes.find((n) => n.title === "Harbour")?.box);
    await page.mouse.move(at.x - 5, at.y - 5);
    await page.mouse.move(at.x, at.y, { steps: 4 });
    await expect(page.getByRole("tooltip")).toContainText("Harbour");

    await viewAsSelect(page).selectOption({ label: "Aldric" });

    await expect(page.getByRole("tooltip").filter({ hasText: "Harbour" })).toHaveCount(0);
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

  test("the Tree marks a Node that is not Public on the canvas, in the outline and in the unplaced list", { annotation: { type: "source", description: "src/TreeMode.tsx" } }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    // The Cult is in no containment link, so it is unplaced; Market lies in Marches.
    for (const title of ["Cult of the Seven", "Market"]) {
      await selectNode(page, title);
      await makeUnknown(page);
    }
    await selectNode(page, "Marches");
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await page.getByRole("radio", { name: "All", exact: true }).click();

    const node = async (title: string) => (await readCanvas(page, "tree"))?.nodes.find((n) => n.title === title);
    await expect.poll(async () => (await node("Market"))?.label).toBe("Market (unknown)");
    expect((await node("Market"))?.classes).toContain("not-public");
    expect((await node("Aldric"))?.label).toBe("Aldric");
    expect((await node("Aldric"))?.classes).not.toContain("not-public");
    const outline = page.getByRole("tree", { name: "Tree outline" });
    await expect(outline.locator(".outline-title", { hasText: "Market" })).toHaveText("Market (unknown)");
    await page.getByRole("button", { name: /unplaced Node/ }).click();
    const unplaced = page.getByRole("region", { name: "Unplaced Nodes" });
    await expect(unplaced.getByRole("button", { name: "Cult of the Seven (unknown)", exact: true })).toBeVisible();

    // The legend explains both marks, during View as too. Only the "has secrets" line is for the DM alone.
    const legend = page.getByRole("list", { name: "Legend" });
    await expect(legend).toContainText(NODE_LEGEND);
    await expect(legend).toContainText("Fine dashes, with the level in brackets: not known to everyone");
    await expect(legend).toContainText("has secrets");
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(legend).not.toContainText("has secrets");
    await expect(legend).toContainText(NODE_LEGEND);
    await expect(legend).toContainText("Fine dashes, with the level in brackets: not known to everyone");
    // Nobody knows Market, so Aldric does not see it. Ghosted draws it faded, with its level.
    await expect.poll(() => node("Market")).toBeUndefined();
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect.poll(async () => (await node("Market"))?.label).toBe("Market (unknown)");
    await expect.poll(async () => (await node("Market"))?.classes).toContain("as-of-ghost");
    expect((await node("Market"))?.classes).toContain("not-public");
    await expect(outline.locator(".outline-title", { hasText: "Market" })).toHaveText("Market (unknown)");
  });
});

test.describe("View as and what is secret", () => {
  const SECRET_SOURCE = { type: "source", description: "src/secretNodes.ts" };

  test("a Node is gone for an Audience that does not know it, and there for one that does", { annotation: SECRET_SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Market");
    await makeUnknown(page);
    await selectNode(page, "Aldric");
    await expect.poll(() => titles(page)).toContain("Market");

    await viewAsSelect(page).selectOption({ label: "Aldric" });

    // Harbour and `rules` as before, and now Market with `trades at`, an Edge that everyone knows. The fifth is Aldric: a
    // public Node whose Edges are all out of sight is left out too (ADR 0028), though the canvas keeps it as the focus.
    await expect(viewAs(page).getByRole("button", { name: "5 hidden" })).toBeVisible();
    await expect.poll(() => titles(page)).toEqual(["Aldric"]);
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect
      .poll(async () => (await readCanvas(page, "graph"))?.nodes.find((n) => n.title === "Market")?.classes ?? [])
      .toContain("as-of-ghost");
    const market = async () => (await readCanvas(page, "graph"))?.nodes.find((n) => n.title === "Market");
    const drawn = async () => (await market())?.label;
    await expect.poll(drawn).toBe("Market (unknown)");
    await viewAs(page).getByRole("radio", { name: "Hidden", exact: true }).check();

    // Focused on it, the canvas and the card both say only that the Audience does not know it.
    await selectNode(page, "Market");
    await expect(page.getByText("Aldric does not know this Node.")).toHaveCount(2);
    await expect(page.locator("#index-card")).toHaveCount(0);

    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    const known = nodeKnownBy(page);
    await known.scope("Only these").click();
    await known.knower("Aldric").click();
    await expect(known.summary).toHaveText("Known by Aldric.");
    await known.hiding.click();
    await expect(known.badge).toHaveText("Secret");
    await selectNode(page, "Aldric");
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    // Aldric knows Market now, so `trades at` is back and Aldric keeps an Edge: Harbour and `rules` are left.
    await expect(viewAs(page).getByRole("button", { name: "2 hidden" })).toBeVisible();
    await expect.poll(() => titles(page)).toContain("Market");

    // Aldric knows the Node. The canvas and the card say its level, and not who knows it.
    for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
      await viewAs(page).getByRole("radio", { name: choice, exact: true }).check();
      await expect.poll(drawn).toBe("Market (secret)");
      expect((await market())?.classes).toContain("not-public");
    }
    await selectNode(page, "Market");
    await expect(page.locator("#index-card .card-heading")).toHaveText("Market");
    await expect(known.badge).toHaveText("Secret");
    await expect(known.region).toHaveCount(0);
    await expect(page.locator("#index-card")).not.toContainText(/hiding it|Known by/);
    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    await expect(known.badge).toHaveText("Secret");
    await expect.poll(drawn).toBe("Market (secret)");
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
    await secrets.getByRole("radio", { name: "Only these, secret 2", exact: true }).click();
    await secrets.getByRole("checkbox", { name: "Market knows secret 2", exact: true }).click();
    await selectNode(page, "Market");
    await selectNode(page, "Aldric");

    await viewAsSelect(page).selectOption({ label: "Market" });

    await secrets.locator("summary").click();
    await expect(box(1)).toHaveValue("He gambles.");
    await expect(box(2)).toHaveCount(0);
    await expect(secrets.locator("li.secret-row .audience-badge")).toHaveText("[Little known]");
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

  test("the card's Edges are those the Audience knows, with nothing to add or limit, and the Edge bar closes", { annotation: { type: "source", description: "src/Edges.tsx" } }, async ({ app }) => {
    const page = app.page;
    const card = page.locator("#index-card");
    const edges = card.getByRole("region", { name: "Edges", exact: true });
    const rows = edges.locator(".edge-row");
    const addEdge = edges.getByRole("button", { name: "Add Edge", exact: true });
    const addSecret = card.getByRole("button", { name: "Add Secret", exact: true });
    const knownBy = card.getByRole("group", { name: "Known by", exact: true });
    const dmControls = async () => {
      await expect(rows).toHaveCount(2);
      await expect(edges.locator(".audience-badge")).toHaveText("[Little known]");
      // One for each Edge, and one for the Node itself.
      await expect(knownBy).toHaveCount(3);
      await expect(addEdge).toBeVisible();
      await expect(addSecret).toBeVisible();
    };
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await card.locator("details.card-secrets summary").click();
    await dmControls();
    await tapEdge(page, "trades at");
    const bar = page.getByRole("region", { name: "Selected Edge" });
    await expect(bar).toContainText("trades at");

    // Aldric knows `trades at`, so the bar's Edge is still drawn: only the change of View closes the bar.
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(bar).toHaveCount(0);
    for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
      await viewAs(page).getByRole("radio", { name: choice, exact: true }).check();
      await expect(rows).toHaveCount(1);
      await expect(rows).toContainText("trades at");
      await expect(edges.locator(".audience-badge")).toHaveCount(0);
      await expect(card).not.toContainText("Known by");
      await expect(knownBy).toHaveCount(0);
      await expect(addEdge).toHaveCount(0);
      await expect(edges.locator("form")).toHaveCount(0);
      await expect(addSecret).toHaveCount(0);
    }
    // Ghosted still draws `rules`, faded, so the DM can tap it: its bar names Harbour, and goes when Hidden takes it away.
    await tapEdge(page, "rules");
    await expect(bar).toContainText("Harbour");
    await expect(bar.locator(".audience-badge")).toHaveText("[Little known]");
    await viewAs(page).getByRole("radio", { name: "Hidden", exact: true }).check();
    await expect(bar).toHaveCount(0);
    await tapEdge(page, "trades at");
    await expect(bar).toContainText("trades at");
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect(bar).toHaveCount(0);
    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    await dmControls();

    // Everyone knows `trades at`, but it ends in Market, which nobody knows now: the Cult is left with the Edge it knows.
    await selectNode(page, "Market");
    await makeUnknown(page);
    await selectNode(page, "Aldric");
    await viewAsSelect(page).selectOption({ label: "Cult of the Seven" });
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText("rules");
    await expect(rows.locator(".audience-badge")).toHaveText("[Little known]");
    await expect(card).not.toContainText("Known by");
    await expect(card).not.toContainText("Market");
    // Aldric knows neither Edge. The card says so without a number, and does not claim that there are none.
    await expect(edges.getByText("No Edges in this view.", { exact: true })).toHaveCount(0);
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(rows).toHaveCount(0);
    await expect(edges.getByText("No Edges in this view.", { exact: true })).toBeVisible();
    await expect(edges).not.toContainText("No Edges yet.");
  });

  test("a focus that goes out of sight takes its child form with it, and Tree mode says why it is empty", { annotation: { type: "source", description: "src/Nodes.tsx" } }, async ({ app }) => {
    const page = app.page;
    const item = page.locator("[data-node-item]").getByRole("button", { name: "Market", exact: true });
    const form = page.getByRole("form", { name: "New child of Market" });
    await openSeededWorld(app);
    await selectNode(page, "Market");
    await makeUnknown(page);
    await item.focus();
    await page.keyboard.press("Tab");
    await expect(form).toBeVisible();

    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(form).toHaveCount(0);
    // Tab does not open it again while its Node is hidden.
    await item.focus();
    await page.keyboard.press("Tab");
    await expect(item).not.toBeFocused();
    await expect(form).toHaveCount(0);

    // Once on the canvas and once in the card's place.
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await expect(page.getByText("Aldric does not know this Node.")).toHaveCount(2);
    await expect(page.getByText("This Node contains nothing yet.")).toHaveCount(0);
    await viewAsSelect(page).selectOption({ label: "DM (everything)" });
    await expect(page.getByText("This Node contains nothing yet.")).toBeVisible();
    // The form was closed, not only out of sight.
    await expect(form).toHaveCount(0);
  });
});

test.describe("View as on the Timeline", () => {
  // With an Era: without one the axis has no width, so nothing could show that a hidden Event stretches it.
  test.use({ scenario: "calendar-eras" });

  test("an Event the Audience does not know is on neither the axis nor the tray", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    for (const title of ["Herald", "Siege", "Unsung Feast"]) {
      await selectNode(page, title);
      await makeUnknown(page);
    }
    await page.getByRole("radiogroup", { name: "View mode", exact: true }).getByRole("radio", { name: "Timeline", exact: true }).click();
    const timeline = page.getByRole("region", { name: "Timeline", exact: true });
    // The DM sees both, marked with the level in words and in style, on the axis and in the tray.
    const stack = timeline.getByRole("button", { name: "2 Nodes: Coronation, Herald (unknown)", exact: true });
    const legend = timeline.getByRole("list", { name: "Legend" });
    await expect(timeline.getByRole("button", { name: "Siege (unknown)", exact: true })).toHaveCSS("border-top-style", "dotted");
    await stack.click();
    const stacked = timeline.getByRole("list", { name: "Stacked Nodes" });
    await expect(stacked.getByRole("button", { name: "Herald (unknown)", exact: true })).toHaveCSS("border-top-style", "dotted");
    await expect(stacked.getByRole("button", { name: "Coronation", exact: true })).not.toHaveCSS("border-top-style", "dotted");
    await stack.click();
    const tray = timeline.getByRole("button", { name: "Unplaced (1)", exact: true });
    await tray.click();
    await expect(timeline.getByRole("button", { name: "Unsung Feast (unknown)", exact: true })).toHaveCSS("border-top-style", "dotted");
    await tray.click();
    await expect(legend).toContainText(NODE_LEGEND);
    // The Siege began 20 years before the Coronation, so the DM's axis starts there and an Audience's does not. At era
    // zoom 20 years are about 36 px.
    const axisWidth = () => timeline.locator(".timeline-axis").evaluate((el) => (el as HTMLElement).offsetWidth);
    await expect.poll(axisWidth).toBeGreaterThan(100);
    const dmWidth = await axisWidth();

    // The Timeline cannot fade a Node, so it leaves them out whichever way the canvas treats what is hidden.
    for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
      await viewAs(page).getByRole("radio", { name: choice, exact: true }).check();
      await viewAsSelect(page).selectOption({ label: "Aldric" });
      await expect(timeline.getByRole("button", { name: "Coronation", exact: true })).toBeVisible();
      await expect(timeline.getByRole("button", { name: /Herald|Siege/ })).toHaveCount(0);
      await expect(legend).toContainText(NODE_LEGEND);
      await expect.poll(axisWidth, "the axis begins at the first Event the Audience knows").toBeLessThan(dmWidth - 20);
      await expect(timeline.getByRole("button", { name: "Unplaced (0)", exact: true })).toBeVisible();
      await viewAsSelect(page).selectOption({ label: "DM (everything)" });
      await expect.poll(axisWidth).toBe(dmWidth);
    }

    // An Event that Aldric knows, and not everyone, says its level to him too.
    await selectNode(page, "Coronation");
    const known = nodeKnownBy(page);
    await known.scope("Only these").click();
    await known.knower("Aldric").click();
    await expect(known.badge).toHaveText("Little known");
    await viewAsSelect(page).selectOption({ label: "Aldric" });
    await expect(timeline.getByRole("button", { name: "Coronation (little known)", exact: true })).toHaveCSS("border-top-style", "dotted");
  });
});
