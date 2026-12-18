import { readdirSync, existsSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/RestoreDialog.tsx" };

function checkpointFiles(dataDir: string): string[] {
  const dir = path.join(dataDir, "checkpoints");
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true }).map(String);
}

test.describe("Checkpoints", () => {
  test("Restore an earlier version lists the Checkpoints and Escape closes it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await page.getByRole("button", { name: "Restore an earlier version…" }).click();
    const dialog = page.getByRole("dialog", { name: "Restore an earlier version" });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("button", { name: /\d+ changes?$/ }).first()).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
  });

  test("restoring an earlier version reloads the World and says so", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await page.getByRole("button", { name: "Restore an earlier version…" }).click();
    const dialog = page.getByRole("dialog", { name: "Restore an earlier version" });
    await dialog.getByRole("button", { name: /\d+ changes?$/ }).first().click();
    await dialog.getByRole("button", { name: "Restore", exact: true }).click();
    await expect(page.getByRole("status").filter({ hasText: /^Restored the version from / })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Undo/ })).toBeDisabled();
    await expect(page.locator(".world")).toBeVisible();
  });

  test("closing the window with a change leaves a new Checkpoint in the isolated data folder", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    const before = checkpointFiles(app.dataDir).length;
    expect(before).toBeGreaterThan(0);
    // A change since the open Checkpoint: an Edge's Time State.
    await selectNode(page, "King Aldric");
    await page.locator('section[aria-label="Edges"] li', { hasText: "funds" }).getByLabel(/^Time State for edge/).selectOption("past");
    const exited = await app.closeWindow(20_000);
    expect(exited, "the app exits after the close Checkpoint").toBe(true);
    expect(checkpointFiles(app.dataDir).length).toBeGreaterThan(before);
  });

  test("each Checkpoint in the list shows when it was taken, with its time and change count", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await page.getByRole("button", { name: "Restore an earlier version…" }).click();
    const dialog = page.getByRole("dialog", { name: "Restore an earlier version" });
    const entries = dialog.getByRole("button", { name: /\d+ changes?$/ });
    await expect(entries.first()).toBeVisible();
    const count = await entries.count();
    for (let i = 0; i < count; i++) {
      // Today, Yesterday or a date, then a 24-hour time, then the change count: "Today 14:32, 3 changes".
      await expect(entries.nth(i)).toHaveText(/\d{2}:\d{2}, \d+ changes?$/);
    }
  });
});
