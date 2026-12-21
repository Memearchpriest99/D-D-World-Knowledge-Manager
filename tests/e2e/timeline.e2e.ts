// The Timeline mode's tray, filters and interaction (ADR 0031, ticket 11): the Unplaced tray is collapsed by default,
// a click opens the card, a double-click makes the Node the Graph focus, crowded Nodes stack into a count badge that
// expands, and the Label chips and the neighbours switch narrow the axis. Selection and the tray work from the keyboard.
import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/TimelineMode.tsx" };

test.use({ scenario: "calendar" });

// The Timeline's own region: the Node list and the Graph also show the same names, so Node buttons are found here.
function timelineRegion(page: import("@playwright/test").Page) {
  return page.getByRole("region", { name: "Timeline", exact: true });
}

function timelineTab(page: import("@playwright/test").Page) {
  return page.getByRole("radiogroup", { name: "View mode", exact: true }).getByRole("radio", { name: "Timeline", exact: true });
}

test.describe("the Timeline mode", () => {
  test("the Unplaced tray is collapsed and lists the undated Event", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await timelineTab(page).click();

    const tray = page.getByRole("button", { name: "Unplaced (1)", exact: true });
    await expect(tray).toBeVisible();
    await expect(tray).toHaveAttribute("aria-expanded", "false");
    await tray.click();
    await expect(page.getByRole("list", { name: "Unplaced", exact: true }).getByRole("button", { name: "Unsung Feast" })).toBeVisible();
  });

  test("crowded Nodes stack into a count badge that lists them on click", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await timelineTab(page).click();

    const badge = page.getByRole("button", { name: /^2 Nodes: Coronation, Herald$/ });
    await expect(badge).toBeVisible();
    await expect(badge).toHaveAttribute("aria-expanded", "false");
    await badge.click();
    await expect(page.getByRole("list", { name: "Stacked Nodes", exact: true }).getByRole("button", { name: "Herald" })).toBeVisible();
  });

  test("a click opens the Node's card", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await timelineTab(page).click();

    await timelineRegion(page).getByRole("button", { name: "Siege", exact: true }).click();
    await expect(page.locator(".card-title")).toHaveValue("Siege");
  });

  test("a double-click makes the Node the Graph focus", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await timelineTab(page).click();

    await timelineRegion(page).getByRole("button", { name: "Siege", exact: true }).dblclick();
    await page.getByRole("radiogroup", { name: "View mode", exact: true }).getByRole("radio", { name: "Graph", exact: true }).click();
    await expect(page.locator("[data-node-item]").filter({ hasText: "Siege" }).first()).toBeVisible();
  });

  test("the tray and a Timeline Node work from the keyboard", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await timelineTab(page).click();

    const tray = page.getByRole("button", { name: "Unplaced (1)", exact: true });
    await tray.focus();
    await page.keyboard.press("Enter");
    const feast = page.getByRole("list", { name: "Unplaced", exact: true }).getByRole("button", { name: "Unsung Feast" });
    await feast.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator(".card-title")).toHaveValue("Unsung Feast");
  });

  test("a Label chip narrows the axis to Nodes with that label", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await timelineTab(page).click();

    await timelineRegion(page).getByRole("button", { name: "Battle", exact: true }).click();
    await expect(timelineRegion(page).getByRole("button", { name: "Siege", exact: true })).toBeVisible();
    await expect(timelineRegion(page).getByRole("button", { name: "Coronation", exact: true })).toHaveCount(0);
  });

  test("the neighbours switch keeps only the focus Node's neighbourhood", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");
    await timelineTab(page).click();

    const switcher = page.getByRole("switch", { name: "Neighbours of the focus Node", exact: true });
    await switcher.check();
    await expect(timelineRegion(page).getByRole("button", { name: "Siege", exact: true })).toHaveCount(0);
  });
});
