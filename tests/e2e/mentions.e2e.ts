import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/Edges.tsx" };

test.describe("mention Edges", () => {
  test("a mention Edge deleted in the Edges list stays gone when the text is saved again", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    const hook = page.getByLabel("Hook", { exact: true });
    await hook.fill("Watches @Wandering");
    await page.getByRole("listbox", { name: "Mention suggestions" }).getByRole("button", { name: "Wandering Shrine" }).click();
    const row = page.locator('section[aria-label="Edges"] li', { hasText: "is mentioned" });
    await expect(row).toHaveCount(1);

    await row.getByRole("button", { name: "Delete Edge" }).click();
    await expect(row).toHaveCount(0);

    // Save the text again with the mention unchanged: the Edge must not come back.
    await hook.press("End");
    await hook.pressSequentially(" closely");
    await expect(page.getByText("Saved.")).toBeVisible();
    await expect(page.locator('section[aria-label="Edges"] li', { hasText: "funds" })).toHaveCount(1);
    await expect(row).toHaveCount(0);
  });
});
