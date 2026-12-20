// Needs detail (ADR 0030): the list beside the Stubs list shows the Nodes that carry the built-in Label, in plain words
// when there are none, and removing the Label from a Node closes its item.
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { selectNode } from "./helpers";

function list(app: AppSession) {
  return app.page.getByRole("region", { name: "Needs detail", exact: true });
}

test("with no Node marked, the Needs detail list says so in plain words", async ({ app }) => {
  await openSeededWorld(app);

  await expect(list(app).getByRole("heading", { name: "Needs detail", exact: true })).toBeVisible();
  await expect(list(app).getByText("Nothing is marked Needs detail.")).toBeVisible();
});

test("adding the Label to a Node lists it, and removing the Label closes the item", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await selectNode(page, "Eldermarch");

  await page.getByRole("button", { name: "Add label", exact: true }).click();
  await page.getByRole("list", { name: "Labels you can add" }).getByRole("button", { name: "Needs detail", exact: true }).click();

  await expect(list(app).getByRole("button", { name: "Eldermarch", exact: true })).toBeVisible();

  await page.getByRole("list", { name: "Labels on this Node" }).getByRole("button", { name: "Remove Needs detail" }).click();

  await expect(list(app).getByText("Nothing is marked Needs detail.")).toBeVisible();
});
