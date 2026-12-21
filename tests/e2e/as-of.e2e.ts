// The "as of a date" view (ADR 0031, ticket 12): the scrubber is off by default and shown only with a calendar, the
// date hides what it leaves out, the keyboard reaches the controls, and Ghosted fades those Nodes instead.
import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/AsOfScrubber.tsx" };

test.use({ scenario: "calendar" });

function scrubber(page: import("@playwright/test").Page) {
  return page.getByRole("group", { name: "As of a date", exact: true });
}

test.describe("the as-of view", () => {
  test("the scrubber is shown with a calendar and is off by default", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await expect(scrubber(page)).toBeVisible();
    await expect(scrubber(page).getByRole("checkbox", { name: "As of a date" })).not.toBeChecked();
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Harbour") ?? false).toBe(true);
  });

  test("a date hides the Edge outside its dates and the Event after the date", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await scrubber(page).getByRole("checkbox", { name: "As of a date" }).check();
    const year = scrubber(page).getByLabel("Year");
    await year.fill("200");

    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Harbour") ?? true).toBe(false);
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Coronation") ?? true).toBe(false);
    expect((await readCanvas(page, "graph"))!.nodes.some((n) => n.title === "Market")).toBe(true);
  });

  test("Ghosted keeps those Nodes on the canvas and marks them", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await scrubber(page).getByRole("checkbox", { name: "As of a date" }).check();
    await scrubber(page).getByLabel("Year").fill("200");
    await scrubber(page).getByRole("radio", { name: /^Ghosted/ }).check();

    // Coronation is an Event after year 200, so the ghosted view keeps it on the canvas and marks it. Harbour is reached
    // only by its dated Edge, so the ghosted view fades it too (the shared hidden set, ticket 02).
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.some((n) => n.title === "Coronation") ?? false).toBe(true);
    const coronation = (await readCanvas(page, "graph"))!.nodes.find((n) => n.title === "Coronation")!;
    expect(coronation.classes).toContain("as-of-ghost");
  });

  test("the Earlier month button is reachable from the keyboard", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Aldric");

    await scrubber(page).getByRole("checkbox", { name: "As of a date" }).focus();
    await page.keyboard.press("Space");
    const earlier = scrubber(page).getByRole("button", { name: "Earlier month" });
    await earlier.focus();
    await page.keyboard.press("Enter");

    await expect(scrubber(page).getByRole("combobox", { name: /^Month/ })).toHaveValue("5");
  });
});
