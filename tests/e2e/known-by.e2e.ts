// The "Known by" picker in the Edge editor (ADR 0028, ticket 01): the badge and summary show who knows an Edge, checking
// a Node adds it, unchecking the last one returns the Edge to everyone.
import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/KnownByPicker.tsx" };

test.use({ scenario: "audiences" });

// The "rules" Edge from Aldric to Harbour is known only by the Cult of the Seven in the seeded World.
function rulesRow(page: Page) {
  return page.locator('section[aria-label="Edges"] li', { hasText: "rules" });
}

function knownBy(page: Page) {
  return rulesRow(page).getByRole("group", { name: "Known by" });
}

function summary(page: Page) {
  return knownBy(page).locator("p.known-by-summary");
}

test.describe("Known by on an Edge", () => {
  test("the Edge row shows the Audience as a badge and in the picker summary", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await expect(rulesRow(page)).toContainText("[Known by Cult of the Seven]");
    await expect(summary(page)).toHaveText("Known by Cult of the Seven.");
  });

  test("checking another Node adds it, and unchecking the Cult leaves only that Node", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    // The box is controlled: it shows the saved list, so it changes only once the save has reloaded the Edge.
    const market = knownBy(page).getByRole("checkbox", { name: /^Market knows edge/ });
    await market.click();
    await expect(market).toBeChecked();
    await expect(summary(page)).toContainText("Market");
    await expect(summary(page)).toContainText("Cult of the Seven");

    const cult = knownBy(page).getByRole("checkbox", { name: /^Cult of the Seven knows edge/ });
    await cult.click();
    await expect(cult).not.toBeChecked();
    await expect(summary(page)).toHaveText("Known by Market.");
    await expect(rulesRow(page)).toContainText("[Known by Market]");
  });

  test("unchecking every Audience makes the Edge known to everyone", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    const cult = knownBy(page).getByRole("checkbox", { name: /^Cult of the Seven knows edge/ });
    await cult.click();
    await expect(cult).not.toBeChecked();
    await expect(summary(page)).toHaveText("Known to everyone. Pick Nodes to limit who knows it.");
    // The picker always shows its "Known by" legend; the badge in brackets is what goes.
    await expect(rulesRow(page)).not.toContainText("[Known by");
  });
});

test.describe("Known by on a card with 599 Edges", () => {
  test.use({ scenario: "large" });

  test("only the first pickers list their Nodes, the others keep the same room and fill in when scrolled to", { annotation: SOURCE }, async ({ app }) => {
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
