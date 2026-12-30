// The merged search and the Label chips (ticket 03): one search field for titles and for meaning, and one Label filter
// that combines with the query.
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { makeUnknown, selectNode } from "./helpers";

const NO_GPU = [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }];

function searchField(app: AppSession) {
  return app.page.getByRole("searchbox", { name: "Search Nodes" });
}

function chip(app: AppSession, name: string) {
  return app.page.getByRole("button", { name, exact: true });
}

test.describe("title search and Label chips", () => {
  test("there is one search field, in title mode, with no index line", async ({ app }) => {
    await openSeededWorld(app);
    await expect(searchField(app)).toBeVisible();
    await expect(app.page.getByRole("searchbox")).toHaveCount(1);
    await expect(app.page.getByRole("radio", { name: "By title" })).toBeChecked();
    await expect(app.page.getByRole("status", { name: "Search index" })).toHaveCount(0);
    await expect(app.page.getByLabel("Show Nodes with Label")).toHaveCount(0);
  });

  test("title matches update per keystroke, and clearing the field brings the Node list back", async ({ app }) => {
    await openSeededWorld(app);
    await expect(app.page.locator("[data-node-item]").first()).toBeVisible();
    const everyNode = await app.page.locator("[data-node-item]").count();
    const list = app.page.getByRole("list", { name: "Search results" });
    await searchField(app).fill("Port");
    await expect(list).toBeVisible();
    await expect(list.getByRole("button", { name: "Port Vell", exact: true })).toBeVisible();

    await searchField(app).fill("Zz");
    await expect(app.page.getByText("No Nodes match.")).toBeVisible();

    await searchField(app).fill("");
    await expect(app.page.getByRole("list", { name: "Node list" })).toBeVisible();
    await expect(app.page.locator("[data-node-item]")).toHaveCount(everyNode);
  });

  test("Escape clears the field and Ctrl+F focuses it", async ({ app }) => {
    await openSeededWorld(app);
    await searchField(app).fill("Port");
    await searchField(app).press("Escape");
    await expect(searchField(app)).toHaveValue("");
    await expect(app.page.getByRole("list", { name: "Node list" })).toBeVisible();

    await app.page.locator("[data-node-item]").first().click();
    await app.page.keyboard.press("Control+f");
    await expect(searchField(app)).toBeFocused();
  });

  test("a Label chip filters the list, a second click clears it, and it combines with the query", async ({ app }) => {
    await openSeededWorld(app);
    await expect(app.page.locator("[data-node-item]").first()).toBeVisible();
    const everyNode = await app.page.locator("[data-node-item]").count();
    await chip(app, "Planet").click();
    await expect(chip(app, "Planet")).toHaveAttribute("aria-pressed", "true");
    await expect(app.page.locator("[data-node-item]")).toHaveCount(2);
    await expect(app.page.locator("[data-node-item]", { hasText: "Eldermarch" })).toHaveCount(1);

    await searchField(app).fill("Sable");
    await expect(app.page.locator("[data-node-item]")).toHaveCount(1);
    await expect(app.page.getByRole("list", { name: "Search results" }).getByRole("button", { name: "Sable Isle", exact: true })).toBeVisible();

    // The query with a chip that excludes its only match says so.
    await searchField(app).fill("Port");
    await expect(app.page.getByText("No Nodes match.")).toBeVisible();

    await searchField(app).fill("");
    await chip(app, "Planet").click();
    await expect(chip(app, "Planet")).toHaveAttribute("aria-pressed", "false");
    await expect(app.page.locator("[data-node-item]")).toHaveCount(everyNode);
  });

  test("the Label filter is one group of chips, with no Label dropdown", async ({ app }) => {
    await openSeededWorld(app);
    await expect(app.page.getByRole("group", { name: "Filter by Label" })).toBeVisible();
    // The View as picker (ticket 02) is a combobox too; only a Label dropdown is ruled out here.
    await expect(app.page.getByRole("combobox", { name: /label/i })).toHaveCount(0);
  });
});

test.describe("search by meaning with AI unavailable", () => {
  test.use({ fakeAi: { devices: NO_GPU } });

  test("the mode switch keeps the text, clears the results, and shows the index line only here, with no secrets switch", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await searchField(app).fill("salt roads");
    await expect(page.getByText("No Nodes match.")).toBeVisible();

    await page.getByRole("radio", { name: "By meaning" }).check();
    await expect(searchField(app)).toHaveValue("salt roads");
    await expect(page.getByRole("status", { name: "Search index" })).toHaveText(
      "Search by meaning is off while AI is off. Searches use keywords in titles and hooks.",
    );
    await expect(page.getByRole("checkbox", { name: /Include\s+DM Secrets/i })).toHaveCount(0);
    // Results were cleared by the switch: the list waits for Enter.
    await expect(page.getByText("Press Enter to search by meaning.")).toBeVisible();

    await searchField(app).press("Enter");
    await expect(page.locator(".lore-fallback")).toHaveText(
      "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.",
    );
    await expect(page.getByRole("list", { name: "Search results" }).getByRole("button", { name: "Khazan", exact: true })).toBeVisible();

    // Back to titles: the index line is gone.
    await page.getByRole("radio", { name: "By title" }).check();
    await expect(page.getByRole("status", { name: "Search index" })).toHaveCount(0);
  });

  // ADR 0034, amendment of 2026-12-30: nothing is hidden from the DM.
  test("the keyword fallback of a meaning search finds a Node that nobody knows", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await selectNode(page, "Khazan");
    await makeUnknown(page);
    await page.getByRole("radio", { name: "By meaning" }).check();
    await searchField(app).fill("salt roads");
    await searchField(app).press("Enter");
    await expect(page.getByRole("list", { name: "Search results" }).getByRole("button", { name: "Khazan", exact: true })).toBeVisible();
  });

  test("a meaning result opens its card, and a Label chip narrows meaning results too", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await page.getByRole("radio", { name: "By meaning" }).check();
    await searchField(app).fill("salt roads");
    await searchField(app).press("Enter");
    await page.getByRole("list", { name: "Search results" }).getByRole("button", { name: "Khazan", exact: true }).click();
    await expect(page.locator("#index-card .card-title")).toHaveValue("Khazan");

    await chip(app, "Planet").click();
    await expect(page.getByText("Nothing in this World matches.")).toBeVisible();
  });
});

test("undoing the creation of the Label a chip filters by clears the filter, so the Node list is whole again", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await expect(page.locator("[data-node-item]").first()).toBeVisible();
  const everyNode = await page.locator("[data-node-item]").count();
  await selectNode(page, "Eldermarch");
  await page.getByRole("button", { name: "Add label" }).click();
  await page.getByLabel("New Label name").fill("Scratch Guild");
  await page.getByRole("button", { name: "Create Label" }).click();
  await expect(chip(app, "Scratch Guild")).toBeVisible();
  await chip(app, "Scratch Guild").click();
  await expect(chip(app, "Scratch Guild")).toHaveAttribute("aria-pressed", "true");

  // Undo the Label's addition to the Node, then its creation: the chip goes, and the filter with it.
  const undo = page.getByRole("button", { name: /^Undo/ });
  await expect(undo).toBeEnabled();
  await undo.click();
  await expect(undo).toBeEnabled();
  await undo.click();
  await expect(chip(app, "Scratch Guild")).toHaveCount(0);
  await expect(page.locator("[data-node-item]")).toHaveCount(everyNode);
});
