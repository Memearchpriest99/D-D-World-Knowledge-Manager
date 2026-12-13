import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/UndoRedo.tsx, src/undo.ts" };

test.describe("undo of typed text", () => {
  test("typing in a text field is one Undo step", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    const hook = page.getByLabel("Hook", { exact: true });
    const before = await hook.inputValue();

    await hook.click();
    await hook.press("End");
    await hook.pressSequentially(" and more words");
    await expect(page.getByText("Saved.")).toBeVisible();
    await expect(hook).toHaveValue(before + " and more words");

    // One click on Undo takes back everything typed, not one character.
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(hook).toHaveValue(before);
    await expect(page.getByRole("button", { name: /^Redo/ })).toBeEnabled();
  });

  test("Ctrl+Z inside a text field is left to the field and does not undo the latest change", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    const select = page.locator('section[aria-label="Edges"] li', { hasText: "funds" }).getByLabel(/^Time State for edge/);
    await select.selectOption("past");
    await expect(select).toHaveValue("past");

    // The Edge change is the latest step. With focus in a text field, Ctrl+Z is the field's own and must not run the app's Undo.
    const hook = page.getByLabel("Hook", { exact: true });
    await hook.click();
    await hook.press("Control+z");

    // The app's Undo did not run: the Edge is still past.
    await expect(select).toHaveValue("past");
  });
});
