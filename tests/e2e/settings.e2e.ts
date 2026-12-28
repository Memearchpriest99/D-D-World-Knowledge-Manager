// The settings dialog (ticket 02): one modal behind a gear, with labelled sections, on the World screen and the start screen.
import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { selectNode } from "./helpers";

const WORLD_SECTIONS = ["Tiers", "AI and GPU", "Diagnostics", "Labels", "Onboarding summaries", "Keyboard shortcuts"];

function gear(app: AppSession) {
  return app.page.getByRole("button", { name: "Settings", exact: true });
}

function dialog(app: AppSession) {
  return app.page.getByRole("dialog", { name: "Settings" });
}

/** Every file under a folder whose bytes contain the text. */
function filesHolding(dir: string, text: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const file = path.join(dir, name);
    if (statSync(file).isDirectory()) return filesHolding(file, text);
    return readFileSync(file).includes(Buffer.from(text, "utf8")) ? [file] : [];
  });
}

test.describe("on the World screen", () => {
  test("the gear opens a modal with every section; Escape closes it and returns focus to the gear", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await gear(app).click();
    await expect(dialog(app)).toBeVisible();
    for (const name of WORLD_SECTIONS) {
      await expect(dialog(app).getByRole("region", { name, exact: true }), name).toBeVisible();
    }
    // Focus is trapped: Tab never leaves the dialog.
    for (let i = 0; i < 40; i++) {
      await page.keyboard.press("Tab");
      expect(await page.evaluate(() => document.activeElement?.closest("dialog") !== null)).toBe(true);
    }
    await page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
    await expect(gear(app)).toBeFocused();
  });

  test("the Shortcuts entry and Ctrl+/ open the dialog on the keyboard list", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
    await expect(dialog(app)).toBeVisible();
    await expect(dialog(app).getByRole("region", { name: "Keyboard shortcuts", exact: true })).toContainText("Ctrl+N");
    await page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
    await page.keyboard.press("Control+/");
    await expect(dialog(app)).toBeVisible();
    await expect(dialog(app).getByRole("region", { name: "Keyboard shortcuts", exact: true })).toContainText("Ctrl+Z");
    await page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
  });

  test("a dialog reopened in the same task as its close still shows its sections", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await gear(app).click();
    await expect(dialog(app)).toBeVisible();
    // A dialog's close event runs in a later task than the close. Closing and reopening in one task, as a quick Escape
    // then Ctrl+/ can, leaves that event pending after the dialog is open again. The open dialog must keep its sections.
    await page.evaluate(async () => {
      const d = document.querySelector<HTMLDialogElement>("dialog.settings-dialog")!;
      const closeEvent = new Promise((resolve) => d.addEventListener("close", resolve, { once: true }));
      d.close();
      d.showModal();
      await closeEvent;
      // Let the app handle that close event and render before the test reads the dialog.
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    await expect(dialog(app).getByRole("region", { name: "Keyboard shortcuts", exact: true })).toContainText("Ctrl+Z");
    await dialog(app).getByRole("button", { name: "Close", exact: true }).click();
    await expect(dialog(app)).toBeHidden();
  });

  test("the Tiers section lists the Tiers from the top down", async ({ app }) => {
    await openSeededWorld(app);
    await gear(app).click();
    const tiers = dialog(app).getByRole("region", { name: "Tiers", exact: true });
    // The Tiers load when the dialog opens: wait for the bottom Tier before reading the order.
    await expect(tiers).toContainText("Dungeon/POI");
    const text = await tiers.innerText();
    const order = ["World", "Planet", "Continent", "Country/Kingdom", "City", "Town/Village", "Dungeon/POI"].map((n) => text.indexOf(n));
    expect(order.every((i) => i >= 0)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(text).toContain("Labels in no Tier");
  });

  test("a Label moves to another Tier from its select by keyboard, the status names the move, and it stays moved", { annotation: { type: "source", description: "src/TierSettings.tsx" } }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await gear(app).click();
    const tiers = dialog(app).getByRole("region", { name: "Tiers", exact: true });
    await expect(tiers).toContainText("Dungeon/POI");
    // Pinned to one Label's select by name: a move re-sorts the Tiers, so the first select on the page can be another Label's.
    const firstSelect = tiers.getByLabel(/^Tier for /).first();
    const label = ((await firstSelect.getAttribute("aria-label")) ?? "").replace("Tier for ", "");
    const select = tiers.getByLabel(`Tier for ${label}`, { exact: true });
    const optionText = (el: HTMLSelectElement) => el.selectedOptions[0]?.text ?? "";
    const from = await select.evaluate(optionText);
    await select.focus();
    // On a closed select ArrowDown moves to the next option (Tiers top to bottom, then No Tier), and the change saves.
    await page.keyboard.press("ArrowDown");
    await expect(select).toBeEnabled();
    const to = await select.evaluate(optionText);
    expect(to, "the key moved the select to another option").not.toBe(from);
    const expected =
      to === "No Tier" ? `Removed ${label} from ${from}` : from === "No Tier" ? `Assigned ${label} to ${to}` : `Moved ${label} to ${to}`;
    await expect(dialog(app).getByRole("status").filter({ hasText: expected })).toBeVisible();

    // The move is written to the World: after the dialog closes and reopens, the Label is still in its new Tier.
    await page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
    await gear(app).click();
    // Exact: the built-in World Rules Label has a select too, and "Tier for World" is a prefix of its name.
    await expect.poll(async () => tiers.getByLabel(`Tier for ${label}`, { exact: true }).evaluate(optionText)).toBe(to);
  });

  test("after a keyboard move the moved Label's select keeps focus, and a second ArrowDown moves the same Label again", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await gear(app).click();
    const tiers = dialog(app).getByRole("region", { name: "Tiers", exact: true });
    await expect(tiers).toContainText("Dungeon/POI");
    const label = ((await tiers.getByLabel(/^Tier for /).first().getAttribute("aria-label")) ?? "").replace("Tier for ", "");
    const select = tiers.getByLabel(`Tier for ${label}`, { exact: true });
    const optionText = (el: HTMLSelectElement) => el.selectedOptions[0]?.text ?? "";
    const moveText = (from: string, to: string) =>
      to === "No Tier" ? `Removed ${label} from ${from}` : from === "No Tier" ? `Assigned ${label} to ${to}` : `Moved ${label} to ${to}`;
    const from = await select.evaluate(optionText);
    await select.focus();
    await page.keyboard.press("ArrowDown");
    await expect(select).toBeEnabled();
    const first = await select.evaluate(optionText);
    expect(first, "the key moved the select to another option").not.toBe(from);
    // The move remounts the Tier lists, so focus must come back to this Label's select, not the page body.
    await expect(select, "focus stays on the moved Label's select").toBeFocused();
    await expect(dialog(app).getByRole("status").filter({ hasText: moveText(from, first) })).toBeVisible();

    await page.keyboard.press("ArrowDown");
    await expect(select).toBeEnabled();
    const second = await select.evaluate(optionText);
    expect(second, "the second key moved the same select again").not.toBe(first);
    await expect(select).toBeFocused();
    await expect(dialog(app).getByRole("status").filter({ hasText: moveText(first, second) })).toBeVisible();
  });

  test("a Tier select stays on the new Tier while a slow Tier list reload is still pending after a keyboard move", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await gear(app).click();
    const tiers = dialog(app).getByRole("region", { name: "Tiers", exact: true });
    await expect(tiers).toContainText("Dungeon/POI");
    const label = ((await tiers.getByLabel(/^Tier for /).first().getAttribute("aria-label")) ?? "").replace("Tier for ", "");
    const select = tiers.getByLabel(`Tier for ${label}`, { exact: true });
    const optionText = (el: HTMLSelectElement) => el.selectedOptions[0]?.text ?? "";
    const from = await select.evaluate(optionText);
    // Delays only the Tier list reads made after the move, so the save finishes before the list shows it. The select must
    // not come back enabled on the old Tier in that gap (a second key would then act on the old value). The delay is on the
    // webview's request for list_tiers, so the app is unchanged.
    const reads = { slow: false };
    await page.route("**/*", async (route) => {
      const url = route.request().url();
      if (reads.slow && url.includes("list_tiers")) await new Promise((resolve) => setTimeout(resolve, 400));
      await route.fallback();
    });
    reads.slow = true;
    await select.focus();
    await page.keyboard.press("ArrowDown");
    await expect(select).toBeEnabled();
    const to = await select.evaluate(optionText);
    expect(to, "the select is enabled on the Tier the key moved it to").not.toBe(from);
    await expect.poll(async () => tiers.getByLabel(`Tier for ${label}`, { exact: true }).evaluate(optionText)).toBe(to);
  });

  test("the Labels section refuses to rename or delete a built-in Label, and a custom Label in use", async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    await page.getByRole("button", { name: "Create Node" }).waitFor();

    // A custom Label, put on the selected Node.
    await selectNode(page, "Eldermarch");
    await page.getByRole("button", { name: "Add label" }).click();
    await page.getByLabel("New Label name").fill("Harbour Guild");
    await page.getByRole("button", { name: "Create Label" }).click();
    await expect(page.getByRole("list", { name: "Labels on this Node" }).getByText("Harbour Guild", { exact: true })).toBeVisible();

    await gear(app).click();
    const labels = dialog(app).getByRole("region", { name: "Labels", exact: true });
    await expect(labels.getByRole("button", { name: "Rename Planet" })).toBeDisabled();
    await expect(labels.getByRole("button", { name: "Delete Planet" })).toBeDisabled();
    await expect(labels.getByText("Built-in Labels cannot be renamed or deleted.").first()).toBeVisible();

    await labels.getByRole("button", { name: "Rename Harbour Guild" }).click();
    await labels.getByRole("textbox", { name: "New name for Harbour Guild" }).fill("Guild");
    await labels.getByRole("button", { name: "Save Name" }).click();
    await expect(labels.getByRole("status")).toHaveText("Renamed to Guild.");

    await labels.getByRole("button", { name: "Delete Guild" }).click();
    await expect(labels.getByRole("alert")).toContainText("Guild is still on 1 Node.");
    await page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
    // The refusal filters the Node list to the Nodes that still carry the Label.
    await expect(page.locator("[data-node-item]")).toHaveCount(1);
  });

  test("the summaries section says when none are saved", async ({ app }) => {
    await openSeededWorld(app);
    await gear(app).click();
    await expect(dialog(app).getByRole("region", { name: "Onboarding summaries", exact: true })).toContainText(
      "No onboarding summaries saved.",
    );
  });
});

test.describe("with a saved onboarding summary", () => {
  test.use({ scenario: "summary" });

  test("the summary opens to its text and Nodes, and deleting it for good leaves it in no file", async ({ app }) => {
    const phrase = "port city of glass towers";
    await openSeededWorld(app);
    await gear(app).click();
    const saved = dialog(app).getByRole("region", { name: "Onboarding summaries", exact: true });

    await saved.getByRole("button", { name: "Conversational onboarding", exact: true }).click();
    const opened = saved.getByLabel("Onboarding summary", { exact: true });
    await expect(opened).toContainText("Harasia is a port city of glass towers, ruled by Lady Veyl.");
    await expect(opened).toContainText("Nodes created: Harasia, Lady Veyl");
    expect(filesHolding(app.dataDir, phrase).length).toBeGreaterThan(0);

    // Delete asks first, and nothing goes until it is confirmed.
    await saved.getByRole("button", { name: "Delete Conversational onboarding", exact: true }).click();
    await expect(saved.getByRole("group", { name: "Confirm delete" })).toContainText("It cannot be undone.");
    expect(filesHolding(app.dataDir, phrase).length).toBeGreaterThan(0);

    await saved.getByRole("button", { name: "Delete for good", exact: true }).click();
    await expect(saved).toContainText("No onboarding summaries saved.");
    await expect(saved.getByRole("alert")).toHaveCount(0);
    expect(filesHolding(app.dataDir, phrase)).toEqual([]);
  });
});

test.describe("on the start screen", () => {
  test("the gear offers AI and GPU and Diagnostics only", async ({ app }) => {
    await app.page.waitForSelector("main.start", { timeout: 30_000 });
    await gear(app).click();
    await expect(dialog(app)).toBeVisible();
    await expect(dialog(app).getByRole("region", { name: "AI and GPU", exact: true })).toBeVisible();
    await expect(dialog(app).getByRole("region", { name: "Diagnostics", exact: true })).toBeVisible();
    for (const name of ["Tiers", "Labels", "Onboarding summaries", "Keyboard shortcuts"]) {
      await expect(dialog(app).getByRole("region", { name, exact: true })).toHaveCount(0);
    }
    await app.page.keyboard.press("Escape");
    await expect(dialog(app)).toBeHidden();
    await expect(gear(app)).toBeFocused();
  });
});
