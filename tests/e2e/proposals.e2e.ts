import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/SessionProposals.tsx" };

test.describe("Session Log proposals", () => {
  test("accepting a proposal with a typed Predicate and a swapped direction creates the Edge", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toBeVisible();
    await page.getByRole("button", { name: "Swap Direction of Lord Mire → The Far Isles" }).click();
    const accept = page.getByRole("button", { name: "Accept new Edge The Far Isles → Lord Mire" });
    await expect(accept).toBeVisible();
    await expect(accept).toBeDisabled();
    // The row that holds the Accept button is the innermost element containing it and a Predicate field.
    await page.locator("div, li").filter({ has: accept }).filter({ has: page.getByLabel("Predicate", { exact: true }) }).last().getByLabel("Predicate", { exact: true }).fill("located in");
    await expect(accept).toBeEnabled();
    await accept.click();
    await expect(page.getByRole("status").filter({ hasText: "Edge created: The Far Isles located in Lord Mire" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Accept new Edge The Far Isles → Lord Mire" })).toHaveCount(0);
  });

  test("a dismissed proposal stays dismissed after the Session Log is reopened", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    await page.getByRole("button", { name: "Dismiss proposal Lord Mire → The Far Isles" }).click();
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toHaveCount(0);
    await selectNode(page, "King Aldric");
    await selectNode(page, "Session 12");
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toHaveCount(0);
  });
});
