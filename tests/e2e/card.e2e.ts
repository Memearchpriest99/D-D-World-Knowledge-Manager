// The index card (ticket 05): the Node's title heads it, the sections run in order, Edges and Labels fold and keep
// their state across Nodes, Labels are chips with an Add label popover, and the delete confirmation names a blocking Label.
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { selectNode } from "./helpers";

function gear(app: AppSession) {
  return app.page.getByRole("button", { name: "Settings", exact: true });
}

function labelChips(app: AppSession) {
  return app.page.getByRole("list", { name: "Labels on this Node" });
}

// The card's section controls and DM Secrets and Delete, in document order.
async function cardOrder(app: AppSession): Promise<string[]> {
  return app.page.evaluate(() => {
    const card = document.getElementById("index-card");
    if (!card) return [];
    const items = card.querySelectorAll(".card-section-toggle, details.card-secrets > summary, #delete-node");
    return [...items].map((el) => (el.textContent ?? "").replace(/Hidden at the table/, "").trim());
  });
}

test("the card is headed by the Node's title, with Edges, Labels, DM Secrets and Delete in that order", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");
  const cardTitle = await page.locator("#index-card .card-title").inputValue();
  expect(cardTitle).toBe("Eldermarch");
  await expect(page.locator("#index-card").getByRole("heading", { level: 2, name: "Eldermarch", exact: true })).toBeVisible();
  expect(await cardOrder(app)).toEqual(["Edges", "Labels", "DM Secrets", "Delete Node"]);
});

test("DM Secrets is collapsed by default and marked as hidden", async ({ app }) => {
  await openSeededWorld(app);
  await selectNode(app.page, "Eldermarch");
  const secrets = app.page.locator("details.card-secrets");
  await expect(secrets).not.toHaveAttribute("open", "");
  await expect(secrets.getByText("Hidden at the table")).toBeVisible();
});

test("Edges and Labels fold and unfold, and keep their state when another Node is selected", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");
  const edges = page.getByRole("button", { name: "Edges", exact: true });
  const labels = page.getByRole("button", { name: "Labels", exact: true });
  await expect(edges).toHaveAttribute("aria-expanded", "true");
  await edges.click();
  await labels.click();
  await expect(edges).toHaveAttribute("aria-expanded", "false");
  await expect(labels).toHaveAttribute("aria-expanded", "false");
  await expect(labelChips(app)).toBeHidden();

  await selectNode(page, "Sable Isle");
  await expect(page.locator("#index-card .card-title")).toHaveValue("Sable Isle");
  await expect(page.getByRole("button", { name: "Edges", exact: true })).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByRole("button", { name: "Labels", exact: true })).toHaveAttribute("aria-expanded", "false");

  await page.getByRole("button", { name: "Labels", exact: true }).click();
  await expect(labelChips(app)).toBeVisible();
});

test("removing a Label chip takes it off the Node, and removing the last one leaves Unsorted", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(1);
  await page.getByRole("button", { name: "Add label" }).click();
  await page.getByRole("list", { name: "Labels you can add" }).getByRole("button").first().click();
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(2);

  await labelChips(app).getByRole("button", { name: "Remove Planet" }).click();
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(1);
  await expect(labelChips(app).getByRole("listitem")).not.toContainText("Planet");

  await labelChips(app).getByRole("button", { name: /^Remove / }).click();
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(1);
  await expect(labelChips(app)).toContainText("Unsorted");
});

test("the delete confirmation names the Label that blocks deleting a Label, and rows show no Blocks delete chip", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");
  await page.getByRole("button", { name: "Add label" }).click();
  await page.getByLabel("New Label name").fill("Harbour Guild");
  await page.getByRole("button", { name: "Create Label" }).click();
  await expect(labelChips(app).getByText("Harbour Guild", { exact: true })).toBeVisible();

  // Deleting the Label while a Node uses it is refused, and marks that Node as blocking.
  await gear(app).click();
  const labels = page.getByRole("dialog", { name: "Settings" }).getByRole("region", { name: "Labels", exact: true });
  await labels.getByRole("button", { name: "Delete Harbour Guild" }).click();
  await expect(labels.getByRole("alert")).toContainText("Harbour Guild is still on 1 Node.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Settings" })).toBeHidden();
  await expect(page.getByText("Blocks delete")).toHaveCount(0);

  await selectNode(page, "Eldermarch");
  await page.getByRole("button", { name: "Delete Node" }).click();
  await expect(page.getByRole("alertdialog", { name: "Confirm Node deletion" })).toContainText("It is on Harbour Guild");
});

test("focus stays in the Labels section: a removed chip hands focus to the chip that takes its place, and Escape in the popover returns it to Add label", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");
  const addLabel = page.getByRole("button", { name: "Add label", exact: true });
  await addLabel.click();
  await page.getByRole("list", { name: "Labels you can add" }).getByRole("button").first().click();
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(2);
  // Picking from the popover closes it and puts focus back on Add label.
  await expect(addLabel).toBeFocused();

  await labelChips(app).getByRole("button", { name: /^Remove / }).first().click();
  await expect(labelChips(app).getByRole("listitem")).toHaveCount(1);
  await expect(labelChips(app).getByRole("button", { name: /^Remove / })).toBeFocused();

  await addLabel.click();
  await page.getByLabel("New Label name").focus();
  await page.keyboard.press("Escape");
  await expect(page.locator("#add-label-popover")).toHaveCount(0);
  await expect(addLabel).toBeFocused();
});

test("typing on the card autosaves it after a pause and says Saved, and the text is there when the Node is opened again", { annotation: { type: "source", description: "src/Nodes.tsx" } }, async ({ app }) => {
  const page = app.page;
  await openSeededWorld(app);
  await selectNode(page, "King Aldric");
  const hook = page.getByLabel("Hook", { exact: true });
  await hook.press("End");
  await hook.pressSequentially(" (autosaved)");
  await expect(page.getByRole("status").filter({ hasText: /^\s*Saved\.$/ })).toBeVisible({ timeout: 10_000 });
  await selectNode(page, "Session 12");
  await selectNode(page, "King Aldric");
  await expect(page.getByLabel("Hook", { exact: true })).toHaveValue(/ \(autosaved\)$/);
});
