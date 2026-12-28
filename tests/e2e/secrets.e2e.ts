// DM Secrets on the index card, each with who knows it (ADR 0034, secrets-and-knowers ticket 02): two secrets, a knower,
// undo and redo, the removal warning, and the count in the delete confirmation. A whole Node can be secret too (ticket 04):
// its card says who knows the Node, and that list goes and comes back with the Secret Label.
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { addLabel, readCanvas, selectNode } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/CardSecrets.tsx" };
const NOBODY = "Known by nobody in the World. Only you know this.";

test.use({ scenario: "audiences" });

function section(page: Page) {
  return page.locator("details.card-secrets");
}

function secret(page: Page, n: number) {
  return section(page).getByRole("textbox", { name: `Secret ${n}`, exact: true });
}

function summary(page: Page, n: number) {
  return section(page).getByRole("group", { name: "Known by", exact: true }).nth(n - 1).locator("p.known-by-summary");
}

async function openSecrets(page: Page, title: string) {
  await selectNode(page, title);
  await section(page).locator("summary").click();
}

/** Aldric with two secrets, the first known by Market. Leaving the card saves it, so the knower is a step of its own. */
async function aldricWithTwoSecrets(app: AppSession) {
  const page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Aldric");
  const add = section(page).getByRole("button", { name: "Add Secret", exact: true });
  await add.click();
  await secret(page, 1).fill("He is a changeling.");
  await add.click();
  await secret(page, 2).fill("He gambles.");
  await selectNode(page, "Market");
  await openSecrets(page, "Aldric");
  await expect(secret(page, 1)).toHaveValue("He is a changeling.");
  await expect(secret(page, 2)).toHaveValue("He gambles.");
  await expect(summary(page, 1)).toHaveText(NOBODY);

  await section(page).getByRole("checkbox", { name: "Market knows secret 1", exact: true }).click();
  await expect(summary(page, 1)).toHaveText("Known by Market.");
}

test("each secret says who knows it, and a knower is undone and redone", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await aldricWithTwoSecrets(app);
  await expect(summary(page, 2)).toHaveText(NOBODY);
  // The Node itself may know its secret.
  await expect(section(page).getByRole("checkbox", { name: "Aldric knows secret 1", exact: true })).toBeVisible();

  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(summary(page, 1)).toHaveText(NOBODY);
  await expect(secret(page, 2)).toHaveValue("He gambles.");
  await page.getByRole("button", { name: /^Redo/ }).click();
  await expect(summary(page, 1)).toHaveText("Known by Market.");
});

test("removing a secret warns first and is undone with its knower, whose deletion counts it", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await aldricWithTwoSecrets(app);

  await section(page).getByRole("button", { name: "Remove Secret 1", exact: true }).click();
  const confirm = page.getByRole("alertdialog", { name: "Confirm secret removal" });
  await expect(confirm).toContainText("Older Checkpoints keep this text.");
  await confirm.getByRole("button", { name: "Yes, Remove Secret" }).click();
  await expect(secret(page, 1)).toHaveValue("He gambles.");
  await expect(secret(page, 2)).toHaveCount(0);

  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(secret(page, 1)).toHaveValue("He is a changeling.");
  await expect(summary(page, 1)).toHaveText("Known by Market.");

  await selectNode(page, "Market");
  await page.getByRole("button", { name: "Delete Node", exact: true }).click();
  await expect(page.getByRole("alertdialog", { name: "Confirm Node deletion" })).toContainText(
    "1 Known by entry on a secret or a secret Node will be removed with it.",
  );
});

test("a secret Node says who knows it, and the list goes and comes back with the Label", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await openSeededWorld(app);
  await selectNode(page, "Market");
  const known = page.getByRole("region", { name: "Who knows this Node", exact: true });
  const list = known.locator("p.known-by-summary");
  const chip = page.locator("#index-card .chip-secret-node");
  await expect(known).toHaveCount(0);

  await addLabel(page, "Secret");

  await expect(chip).toHaveText("Secret");
  await expect(known).toContainText("Hidden from everyone except those who know it.");
  await expect(list).toHaveText(NOBODY);
  // The DM still sees the Node, and its label on the canvas says that it is secret.
  await expect
    .poll(async () => (await readCanvas(page, "graph"))?.nodes.find((n) => n.title === "Market")?.label)
    .toBe("Market (secret)");
  await known.getByRole("checkbox", { name: "Aldric knows this Node", exact: true }).click();
  await expect(list).toHaveText("Known by Aldric.");

  await page.getByRole("button", { name: "Remove Secret", exact: true }).click();
  await expect(known).toHaveCount(0);
  await expect(chip).toHaveCount(0);
  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(list).toHaveText("Known by Aldric.");

  await page.getByRole("button", { name: "Remove Secret", exact: true }).click();
  await expect(known).toHaveCount(0);
  await addLabel(page, "Secret");
  await expect(list).toHaveText(NOBODY);
});
