import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/UndoRedo.tsx" };

test.describe("undo and redo", () => {
  test("the Undo and Redo buttons, and Ctrl+Z and Ctrl+Y on the canvas, step one change back and forth", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    const select = page.locator('section[aria-label="Edges"] li', { hasText: "funds" }).getByLabel(/^Time State for edge/);
    await expect(select).toHaveValue("current");
    await select.selectOption("past");
    const undo = page.getByRole("button", { name: /^Undo/ });
    await expect(undo).toBeEnabled();
    await undo.click();
    await expect(select).toHaveValue("current");
    await page.getByRole("button", { name: /^Redo/ }).click();
    await expect(select).toHaveValue("past");

    await page.locator("body").click({ position: { x: 1, y: 1 } });
    await page.keyboard.press("Control+z");
    await expect(select).toHaveValue("current");
    await page.keyboard.press("Control+y");
    await expect(select).toHaveValue("past");
  });
});
