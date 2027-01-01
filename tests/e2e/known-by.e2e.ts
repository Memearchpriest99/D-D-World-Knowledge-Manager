// The "Known by" field in the Edge editor (ADR 0034, amendment of 2026-12-30): Everyone, Only these or Nobody, and with
// Only these whether they are hiding it. The Edges list, the Edge bar and the canvases say the level in words, Undo takes
// one choice back, and View as follows it and says the level, never who knows. Deleting the only Node that knows a fact leaves it known
// to nobody (known-by ticket 08).
import { test, expect, openSeededWorld } from "./harness";
import { nodeKnownBy, readCanvas, selectNode, tapEdge } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/KnownByPicker.tsx" };
const NOBODY = "Known by nobody in the World. Only you know this.";
const PICK_SOMEONE = "Pick at least one Node. Nothing is saved until you do.";

test.use({ scenario: "audiences" });

// The "rules" Edge from Aldric to Harbour is known only by the Cult of the Seven in the seeded World, and "trades at", to
// Market, is known to everyone.
function row(page: Page, predicate: string) {
  return page.locator("#index-card .edge-row", { hasText: predicate });
}

/** The parts of one Edge's Known by field. */
function field(page: Page, predicate: string) {
  const edge = row(page, predicate);
  const group = edge.getByRole("group", { name: "Known by", exact: true });
  return {
    badge: edge.locator(".audience-badge"),
    group,
    summary: group.locator("p.known-by-summary"),
    scope: (words: string) => group.getByRole("radio", { name: new RegExp(`^${words}, edge \\d+$`) }),
    hiding: group.getByRole("checkbox", { name: /^They are hiding it, edge \d+$/ }),
    knower: (title: string) => group.getByRole("checkbox", { name: new RegExp(`^${title} knows edge \\d+$`) }),
    knowers: group.getByRole("checkbox", { name: / knows edge \d+$/ }),
  };
}

/** The label a canvas draws for the Edge with this Predicate, on one line, or null when it is not drawn. */
async function drawn(page: Page, predicate: string, kind: "graph" | "tree" = "graph"): Promise<string | null> {
  const labels = ((await readCanvas(page, kind))?.edges ?? []).map((e) => e.label.replace(/\s+/g, " "));
  return labels.find((label) => label.startsWith(predicate)) ?? null;
}

function viewAs(page: Page) {
  return page.getByRole("group", { name: "View as", exact: true });
}

test.describe("Known by on an Edge", () => {
  test("an Edge goes through every level, and the list, the bar and the canvas say each one", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    const known = field(page, "trades at");
    const bar = page.getByRole("region", { name: "Selected Edge" });

    // Public: no badge anywhere, no switch and nobody to pick.
    await expect(known.scope("Everyone")).toBeChecked();
    await expect(known.summary).toHaveText("Known to everyone.");
    await expect(known.badge).toHaveCount(0);
    await expect(known.hiding).toHaveCount(0);
    await expect(known.knowers).toHaveCount(0);
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at");
    await tapEdge(page, "trades at");
    await expect(bar).toContainText("trades at");
    await expect(bar.locator(".audience-badge")).toHaveCount(0);

    // Unknown.
    await known.scope("Nobody").click();
    await expect(known.scope("Nobody")).toBeChecked();
    await expect(known.summary).toHaveText(NOBODY);
    await expect(known.badge).toHaveText("[Unknown]");
    await expect(known.hiding).toHaveCount(0);
    await expect(known.knowers).toHaveCount(0);
    await expect(bar.locator(".audience-badge")).toHaveText("[Unknown]");
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at (unknown)");

    // Little known. Until someone is picked, the saved choice stands and the field says so.
    await known.scope("Only these").click();
    await expect(known.scope("Only these")).toBeChecked();
    await expect(known.summary).toHaveText(PICK_SOMEONE);
    await expect(known.badge).toHaveText("[Unknown]");
    await known.knower("Market").click();
    await expect(known.knower("Market")).toBeChecked();
    await expect(known.summary).toHaveText("Known by Market.");
    await expect(known.badge).toHaveText("[Little known]");
    await expect(known.hiding).not.toBeChecked();
    await expect(bar.locator(".audience-badge")).toHaveText("[Little known]");
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at (little known)");

    // Secret.
    await known.hiding.click();
    await expect(known.hiding).toBeChecked();
    await expect(known.summary).toHaveText("Known by Market. They are hiding it.");
    await expect(known.badge).toHaveText("[Secret]");
    await expect(bar.locator(".audience-badge")).toHaveText("[Secret]");
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at (secret)");

    // The other Edge kept its own level, and the legend explains the mark.
    await expect(field(page, "rules").badge).toHaveText("[Little known]");
    await expect(page.getByRole("list", { name: "Legend" })).toContainText("Fine dashes, with the level in brackets: not known to everyone");

    // Everyone again, and Only these starts afresh.
    await known.scope("Everyone").click();
    await expect(known.badge).toHaveCount(0);
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at");
    await known.scope("Only these").click();
    await expect(known.hiding).not.toBeChecked();
    await expect(known.knower("Market")).not.toBeChecked();
  });

  test("one Undo takes back one choice, a redo restores it, and the choice survives a restart", { annotation: SOURCE }, async ({ app }) => {
    let page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    let known = field(page, "rules");
    await expect(known.badge).toHaveText("[Little known]");
    await expect(known.summary).toHaveText("Known by Cult of the Seven.");
    await known.hiding.click();
    await expect(known.badge).toHaveText("[Secret]");
    await known.scope("Nobody").click();
    await expect(known.badge).toHaveText("[Unknown]");

    await page.getByRole("button", { name: "Undo: Set who knows rules", exact: true }).click();
    await expect(known.badge).toHaveText("[Secret]");
    await expect(known.summary).toHaveText("Known by Cult of the Seven. They are hiding it.");
    await expect(known.hiding).toBeChecked();
    await page.getByRole("button", { name: "Undo: Set who knows rules", exact: true }).click();
    await expect(known.badge).toHaveText("[Little known]");
    await expect(known.hiding).not.toBeChecked();
    await page.getByRole("button", { name: "Redo: Set who knows rules", exact: true }).click();
    await expect(known.badge).toHaveText("[Secret]");

    await app.relaunch();
    page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    known = field(page, "rules");
    await expect(known.badge).toHaveText("[Secret]");
    await expect(known.summary).toHaveText("Known by Cult of the Seven. They are hiding it.");
  });

  test("another Node can be picked, and taking the last one off saves nothing", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    const known = field(page, "rules");

    // The boxes show what is saved, so each changes only once the save has reloaded the Edge.
    await known.knower("Market").click();
    await expect(known.knower("Market")).toBeChecked();
    await expect(known.summary).toContainText("Market");
    await expect(known.summary).toContainText("Cult of the Seven");
    await known.knower("Cult of the Seven").click();
    await expect(known.knower("Cult of the Seven")).not.toBeChecked();
    await expect(known.summary).toHaveText("Known by Market.");

    await known.knower("Market").click();
    await expect(known.summary).toHaveText(PICK_SOMEONE);
    await expect(known.badge).toHaveText("[Little known]");
    await selectNode(page, "Market");
    await selectNode(page, "Aldric");
    await expect(known.summary).toHaveText("Known by Market.");
    await expect(known.knower("Market")).toBeChecked();
  });

  test("a choice that is not saved yet outlives a write elsewhere, and goes when the saved one changes", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    const known = field(page, "trades at");
    await known.scope("Only these").click();
    await expect(known.summary).toHaveText(PICK_SOMEONE);

    // The other Edge's badge changes only once the whole list has been read again.
    await field(page, "rules").hiding.click();
    await expect(field(page, "rules").badge).toHaveText("[Secret]");
    await expect(known.scope("Only these")).toBeChecked();
    await expect(known.summary).toHaveText(PICK_SOMEONE);
    await known.knower("Market").click();
    await expect(known.summary).toHaveText("Known by Market.");
    await expect(known.badge).toHaveText("[Little known]");

    // Taking the last one off is not saved. Undo then changes what is saved, and the field shows that.
    await known.knower("Market").click();
    await expect(known.summary).toHaveText(PICK_SOMEONE);
    await page.getByRole("button", { name: "Undo: Set who knows trades at", exact: true }).click();
    await expect(known.scope("Everyone")).toBeChecked();
    await expect(known.summary).toHaveText("Known to everyone.");
  });

  test("View as leaves out an Edge nobody knows, and says the level of what it draws", { annotation: { type: "source", description: "src/EgoGraph.tsx" } }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await field(page, "trades at").scope("Nobody").click();
    await expect(field(page, "trades at").badge).toHaveText("[Unknown]");
    await field(page, "rules").hiding.click();
    await expect(field(page, "rules").badge).toHaveText("[Secret]");
    const audience = viewAs(page).getByRole("combobox", { name: /^View as/ });

    // The Cult knows `rules` alone. Its level is said, and who knows it is not.
    await audience.selectOption({ label: "Cult of the Seven" });
    await expect(page.locator("#index-card .edge-row")).toHaveCount(1);
    await expect.poll(() => drawn(page, "trades at")).toBeNull();
    await expect.poll(() => drawn(page, "rules")).toBe("rules (secret)");
    await expect(row(page, "rules").locator(".audience-badge")).toHaveText("[Secret]");
    await expect(field(page, "rules").group).toHaveCount(0);
    await expect(page.locator("#index-card")).not.toContainText(/hiding it|Known by/);

    // Ghosted draws what is left out, with its level.
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect.poll(() => drawn(page, "trades at")).toBe("trades at (unknown)");
    await expect.poll(() => drawn(page, "rules")).toBe("rules (secret)");
    await tapEdge(page, "trades at");
    const bar = page.getByRole("region", { name: "Selected Edge" });
    await expect(bar).toContainText("trades at");
    await expect(bar.locator(".audience-badge")).toHaveText("[Unknown]");

    // Market is the end of an Edge that nobody knows: it does not know that Edge either.
    await viewAs(page).getByRole("radio", { name: "Hidden", exact: true }).check();
    await audience.selectOption({ label: "Market" });
    await expect(page.locator("#index-card .edge-row")).toHaveCount(0);
  });
});

test.describe("Deleting the only one who knows", () => {
  test("an Edge, a secret and a Node fall to nobody, the confirmation counts them, and one Undo brings all back", { annotation: { type: "source", description: "src/DeleteNode.tsx" } }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    const cult = "Cult of the Seven";
    const rules = field(page, "rules");
    const market = nodeKnownBy(page);
    const secrets = page.locator("details.card-secrets");
    const secret = secrets.locator("li.secret-row").first();
    const secretSummary = secret.locator("p.known-by-summary");
    const confirm = page.getByRole("alertdialog", { name: "Confirm Node deletion" });
    const askToDelete = () => page.getByRole("button", { name: "Delete Node", exact: true }).click();

    // The Cult alone knows `rules` already. Now it alone knows Market and a secret of Aldric too, and hides both.
    await selectNode(page, "Market");
    await market.scope("Only these").click();
    await market.knower(cult).click();
    await expect(market.summary).toHaveText(`Known by ${cult}.`);
    await market.hiding.click();
    await expect(market.badge).toHaveText("Secret");
    await selectNode(page, "Aldric");
    await secrets.locator("summary").click();
    await secrets.getByRole("button", { name: "Add Secret", exact: true }).click();
    await secrets.getByRole("textbox", { name: "Secret 1", exact: true }).fill("He is a changeling.");
    await secret.getByRole("radio", { name: "Only these, secret 1", exact: true }).click();
    await secret.getByRole("checkbox", { name: `${cult} knows secret 1`, exact: true }).click();
    await expect(secretSummary).toHaveText(`Known by ${cult}.`);
    await secret.getByRole("checkbox", { name: "They are hiding it, secret 1", exact: true }).click();
    await expect(secret.locator(".audience-badge")).toHaveText("[Secret]");

    // Nothing depends on Harbour, so its confirmation has no such line.
    await selectNode(page, "Harbour");
    await askToDelete();
    await expect(confirm).toContainText('Delete "Harbour"?');
    await expect(confirm).not.toContainText("known to nobody");
    // Undo brings a deleted Node back, so the confirmation does not say otherwise.
    await expect(confirm).not.toContainText("cannot be undone");
    await confirm.getByRole("button", { name: "Cancel", exact: true }).click();

    await selectNode(page, cult);
    await askToDelete();
    await expect(confirm).toContainText("3 facts that only this Node knows will be known to nobody.");
    await confirm.getByRole("button", { name: "Yes, Delete Node", exact: true }).click();
    await expect(page.locator("[data-node-item]").getByRole("button", { name: cult, exact: true })).toHaveCount(0);

    // All three are known to nobody. None is known to everyone.
    await selectNode(page, "Aldric");
    await expect(rules.scope("Nobody")).toBeChecked();
    await expect(rules.summary).toHaveText(NOBODY);
    await expect(rules.badge).toHaveText("[Unknown]");
    await expect.poll(() => drawn(page, "rules")).toBe("rules (unknown)");
    await expect(secret.locator(".audience-badge")).toHaveText("[Unknown]");
    await expect(secretSummary).toHaveText(NOBODY);
    await selectNode(page, "Market");
    await expect(market.summary).toHaveText(NOBODY);
    await expect(market.badge).toHaveText("Unknown");

    // One Undo brings back the Cult and everything it knew.
    await page.getByRole("button", { name: `Undo: Delete Node ${cult}`, exact: true }).click();
    await expect(page.locator("[data-node-item]").getByRole("button", { name: cult, exact: true })).toBeVisible();
    await expect(market.summary).toHaveText(`Known by ${cult}. They are hiding it.`);
    await expect(market.badge).toHaveText("Secret");
    await selectNode(page, "Aldric");
    await expect(rules.summary).toHaveText(`Known by ${cult}.`);
    await expect(rules.badge).toHaveText("[Little known]");
    await expect(secretSummary).toHaveText(`Known by ${cult}. They are hiding it.`);
  });
});

test.describe("Known by in Tree mode", () => {
  test.use({ scenario: "audiences-tree" });

  test("a containment link says its level to the DM and in View as", { annotation: { type: "source", description: "src/TreeMode.tsx" } }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await page.getByRole("radio", { name: "All", exact: true }).click();
    // Two links are `part of`: Market's, known to everyone, and Harbour's, known by the Cult.
    const parts = async () =>
      ((await readCanvas(page, "tree"))?.edges ?? [])
        .map((e) => e.label.replace(/\s+/g, " "))
        .filter((label) => label.startsWith("part of"))
        .sort();
    await expect.poll(parts).toEqual(["part of", "part of (little known)"]);
    await expect(page.getByRole("list", { name: "Legend" })).toContainText("Fine dashes, with the level in brackets: not known to everyone");

    const audience = viewAs(page).getByRole("combobox", { name: /^View as/ });
    await audience.selectOption({ label: "Cult of the Seven" });
    await expect.poll(parts).toEqual(["part of", "part of (little known)"]);
    // Aldric does not know Harbour's link: Hidden leaves it out, and Ghosted draws it with its level.
    await audience.selectOption({ label: "Aldric" });
    await expect.poll(parts).toEqual(["part of"]);
    await viewAs(page).getByRole("radio", { name: /^Ghosted/ }).check();
    await expect.poll(parts).toEqual(["part of", "part of (little known)"]);
  });
});

test.describe("Known by on a card with 599 Edges", () => {
  // Every Edge of the Hub is known only by Citizen 001, so each field lists Nodes to pick.
  test.use({ scenario: "large-known-by" });

  test("only the first fields list their Nodes, the others keep the same room and fill in when scrolled to", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Hub");
    const pickers = page.locator("#index-card .edge-row .known-by > ul");
    // 599 rows take longer than the default 5s when other work shares the machine.
    await expect(pickers).toHaveCount(599, { timeout: 20_000 });
    // 10 pickers of 50 Nodes each. All 599 would be 29,950 checkboxes, which made every later step on the page slow.
    await expect(page.locator("#index-card .edge-row .known-by li")).toHaveCount(500);

    // The whole picker is measured: the last checkbox's bottom margin lies outside the list's own box.
    const height = (index: number) => pickers.nth(index).evaluate((el) => el.parentElement!.getBoundingClientRect().height);
    expect(await height(598), "a waiting picker takes the room of a filled one").toBeCloseTo(await height(0), 0);

    await pickers.nth(598).scrollIntoViewIfNeeded();
    await expect(pickers.nth(598).locator("li")).toHaveCount(50);
  });
});

test.describe("Known by on a card with 599 Edges known to everyone", () => {
  test.use({ scenario: "large" });

  test("a field past the first ones lists its Nodes when Only these is chosen, from Everyone and from Nobody", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Hub");
    const rows = page.locator("#index-card .edge-row");
    // 599 rows take longer than the default 5s when other work shares the machine, and so does each reload of them.
    const slow = { timeout: 20_000 };
    await expect(rows).toHaveCount(599, slow);
    const late = (index: number) => {
      const group = rows.nth(index).getByRole("group", { name: "Known by", exact: true });
      return {
        summary: group.locator("p.known-by-summary"),
        scope: (words: string) => group.getByRole("radio", { name: new RegExp(`^${words}, edge \\d+$`) }),
        nodes: group.locator("ul > li"),
      };
    };

    // The eleventh is the first that waits.
    const eleventh = late(10);
    await expect(eleventh.scope("Everyone")).toBeChecked(slow);
    await eleventh.scope("Only these").click();
    await expect(eleventh.nodes).toHaveCount(50);
    await eleventh.nodes.first().getByRole("checkbox").click();
    await expect(eleventh.summary).toHaveText(/^Known by Citizen \d{3}\.$/, slow);
    await expect(eleventh.nodes).toHaveCount(50);

    const last = late(598);
    await last.scope("Nobody").click();
    await expect(last.summary).toHaveText(NOBODY, slow);
    await last.scope("Only these").click();
    await expect(last.nodes).toHaveCount(50);
  });
});
