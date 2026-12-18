// World Rules as pinned context (ADR 0027): the Label catalogue shows the built-in World Rules Label, and names the
// rules the pinned text leaves out when the rules are over the budget.
import { test, expect, openSeededWorld, type AppSession } from "./harness";

function gear(app: AppSession) {
  return app.page.getByRole("button", { name: "Settings", exact: true });
}

function dialog(app: AppSession) {
  return app.page.getByRole("dialog", { name: "Settings" });
}

test("with the World's rules inside the budget, the Labels section shows no budget warning", async ({ app }) => {
  await openSeededWorld(app);
  await gear(app).click();

  const labels = dialog(app).getByRole("region", { name: "Labels", exact: true });
  await expect(labels.getByRole("button", { name: "Rename Planet" })).toBeDisabled();
  await expect(labels.getByRole("note")).toHaveCount(0);
});

test.describe("with more World Rules than the budget holds", () => {
  test.use({ scenario: "rules" });

  test("the Labels section names the built-in World Rules Label and the rules the pinned text leaves out", async ({ app }) => {
    await openSeededWorld(app);
    await gear(app).click();

    const labels = dialog(app).getByRole("region", { name: "Labels", exact: true });
    await expect(labels.getByText("World Rules", { exact: true })).toBeVisible();
    await expect(labels.getByRole("button", { name: "Rename World Rules" })).toBeDisabled();
    await expect(labels.getByRole("button", { name: "Delete World Rules" })).toBeDisabled();
    await expect(labels.getByRole("note")).toContainText("World Rules are left out of the pinned text");
    await expect(labels.getByRole("note")).toContainText("Rule 8");
    await expect(labels.getByRole("note")).not.toContainText("Harasia");
  });
});
