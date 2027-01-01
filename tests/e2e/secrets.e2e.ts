// Secrets on the index card, each with who knows it (ADR 0034, secrets-and-knowers ticket 02): two secrets, a knower,
// undo and redo, the removal warning, and the count in the delete confirmation. A Node says who knows it too
// (known-by ticket 06): its card has the same field and shows the level. Public text that mentions a Node that is not
// Public is warned about and saved (ticket 05). A mention in a secret makes a secret link, which follows the secret (ticket 06).
// A Node that holds a secret says so on the card, the Nodes list and the canvas, and can be filtered by it (ticket 08).
// Each secret is known to everyone, to some or to nobody (known-by ticket 04), and its link says the same level.
// The Nodes list is filtered by level, and the canvas says each level in words and in style (known-by ticket 07).
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { makeUnknown, nodeKnownBy, readCanvas, selectNode, tapEdge } from "./helpers";
import type { Page } from "@playwright/test";

const SOURCE = { type: "source", description: "src/CardSecrets.tsx" };
const NOBODY = "Known by nobody in the World. Only you know this.";
const PICK_SOMEONE = "Pick at least one Node. Nothing is saved until you do.";

test.use({ scenario: "audiences" });

function section(page: Page) {
  return page.locator("details.card-secrets");
}

function secret(page: Page, n: number) {
  return section(page).getByRole("textbox", { name: `Secret ${n}`, exact: true });
}

/** The parts of one secret's Known by field, and the level its row shows. */
function known(page: Page, n: number) {
  const row = section(page).locator("li.secret-row").nth(n - 1);
  const group = row.getByRole("group", { name: "Known by", exact: true });
  return {
    badge: row.locator(".audience-badge"),
    summary: group.locator("p.known-by-summary"),
    scope: (words: string) => group.getByRole("radio", { name: `${words}, secret ${n}`, exact: true }),
    hiding: group.getByRole("checkbox", { name: `They are hiding it, secret ${n}`, exact: true }),
    knower: (title: string) => group.getByRole("checkbox", { name: `${title} knows secret ${n}`, exact: true }),
    knowers: group.getByRole("checkbox", { name: / knows secret \d+$/ }),
  };
}

function summary(page: Page, n: number) {
  return known(page, n).summary;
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

  await known(page, 1).scope("Only these").click();
  await known(page, 1).knower("Market").click();
  await expect(summary(page, 1)).toHaveText("Known by Market.");
}

test("each secret says who knows it, and a knower is undone and redone", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await aldricWithTwoSecrets(app);
  await expect(summary(page, 2)).toHaveText(NOBODY);
  // The Node itself may know its secret.
  await expect(known(page, 1).knower("Aldric")).toBeVisible();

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
  // What the DM loses is one fact that nobody knows any more, and it is counted once.
  await expect(page.getByRole("alertdialog", { name: "Confirm Node deletion" }).getByRole("paragraph")).toHaveText(
    'Delete "Market"? 1 Edge will be removed with it. 1 fact that only this Node knows will be known to nobody.',
  );
});

const NODE_SOURCE = { type: "source", description: "src/NodeKnownBy.tsx" };
const NODE_LEGEND = "Dotted outline, with the level in brackets: a Node not known to everyone";

test("a Node goes through every level, and its card and the canvas say each one", { annotation: NODE_SOURCE }, async ({ app }) => {
  let page = app.page;
  await openSeededWorld(app);
  await selectNode(page, "Market");
  let known = nodeKnownBy(page);
  const market = async () => (await readCanvas(page, "graph"))?.nodes.find((n) => n.title === "Market");
  const drawn = async () => (await market())?.label;
  // The style comes with the words, and is one for the three levels.
  const styled = async () => (await market())?.classes.includes("not-public");
  // Every Node has the field. A Public one has no badge and no mark.
  await expect(known.scope("Everyone")).toBeChecked();
  await expect(known.summary).toHaveText("Known to everyone.");
  await expect(known.badge).toHaveCount(0);
  await expect(known.hiding).toHaveCount(0);
  await expect.poll(drawn).toBe("Market");
  expect(await styled()).toBe(false);
  await expect(page.getByRole("list", { name: "Legend" })).toContainText(NODE_LEGEND);

  await known.scope("Nobody").click();
  await expect(known.summary).toHaveText(NOBODY);
  await expect(known.badge).toHaveText("Unknown");
  await expect.poll(drawn).toBe("Market (unknown)");
  expect(await styled()).toBe(true);

  // Only these waits for a Node: until one is picked, what is saved and its badge stay.
  await known.scope("Only these").click();
  await expect(known.summary).toHaveText(PICK_SOMEONE);
  await expect(known.badge).toHaveText("Unknown");
  await known.knower("Aldric").click();
  await expect(known.summary).toHaveText("Known by Aldric.");
  await expect(known.badge).toHaveText("Little known");
  await expect.poll(drawn).toBe("Market (little known)");
  await known.hiding.click();
  await expect(known.summary).toHaveText("Known by Aldric. They are hiding it.");
  await expect(known.badge).toHaveText("Secret");
  await expect.poll(drawn).toBe("Market (secret)");
  // The Labels have no part in it.
  await expect(page.getByRole("button", { name: "Remove Secret", exact: true })).toHaveCount(0);

  // Each choice is one Undo step, and the World keeps it.
  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(known.badge).toHaveText("Little known");
  await page.getByRole("button", { name: /^Redo/ }).click();
  await expect(known.badge).toHaveText("Secret");
  await app.relaunch();
  page = app.page;
  known = nodeKnownBy(page);
  await openSeededWorld(app);
  await selectNode(page, "Market");
  await expect(known.badge).toHaveText("Secret");
  await expect(known.summary).toHaveText("Known by Aldric. They are hiding it.");
  await expect(known.hiding).toBeChecked();

  await known.scope("Everyone").click();
  await expect(known.badge).toHaveCount(0);
  await expect(known.summary).toHaveText("Known to everyone.");
  await expect.poll(drawn).toBe("Market");
});

test("a choice for the Node that is not saved yet outlives a save of the card, and goes with the card", { annotation: NODE_SOURCE }, async ({ app }) => {
  const page = app.page;
  await openSeededWorld(app);
  await selectNode(page, "Market");
  const known = nodeKnownBy(page);
  await known.scope("Only these").click();
  await expect(known.summary).toHaveText(PICK_SOMEONE);

  await page.getByLabel("Hook", { exact: true }).fill("Stalls by the quay.");
  await expect(page.getByText("Saved.")).toBeVisible();
  await expect(known.scope("Only these")).toBeChecked();
  await expect(known.summary).toHaveText(PICK_SOMEONE);
  await known.knower("Aldric").click();
  await expect(known.badge).toHaveText("Little known");

  // An unsaved choice is not carried to another Node's card.
  await known.scope("Nobody").click();
  await expect(known.badge).toHaveText("Unknown");
  await known.scope("Only these").click();
  await selectNode(page, "Harbour");
  await expect(known.scope("Everyone")).toBeChecked();
  await selectNode(page, "Market");
  await expect(known.scope("Nobody")).toBeChecked();
});

test("public text that mentions a Node that is not Public is saved with a warning, which goes with the mention or the level", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await openSeededWorld(app);
  await selectNode(page, "Market");
  await makeUnknown(page);
  // The DM's own title search still finds the Node.
  const searchBox = page.getByRole("searchbox", { name: "Search Nodes" });
  await searchBox.fill("Market");
  await expect(page.getByRole("list", { name: "Search results" }).getByRole("button", { name: "Market", exact: true })).toBeVisible();
  await searchBox.fill("");

  await selectNode(page, "Aldric");
  const text = "This text names a Node that is not Public: Market. Everyone who knows this text then knows the name.";
  const inHook = page.getByRole("note", { name: "Nodes that are not Public, named in the hook", exact: true });
  const inTraits = page.getByRole("note", { name: "Nodes that are not Public, named in the traits", exact: true });
  const suggestions = page.getByRole("listbox", { name: "Mention suggestions" });
  const hook = page.getByLabel("Hook", { exact: true });
  // Not exact: the label wraps the text area, so Playwright reads the typed text as part of the label.
  const traits = page.getByLabel(/^Traits \(one per line\)/);
  await expect(inHook).toHaveCount(0);

  await hook.fill("Sells at @Mark");
  await suggestions.getByRole("button", { name: "Market", exact: true }).click();
  await expect(inHook).toHaveText(text);
  await expect(inTraits).toHaveCount(0);
  await expect(page.getByText("Saved.")).toBeVisible();
  // Saved as before: the text is there when the card opens again. No new Edge, since Aldric already trades at Market.
  await selectNode(page, "Harbour");
  await expect(inHook).toHaveCount(0);
  await selectNode(page, "Aldric");
  await expect(hook).toHaveValue(/^Sells at @\[Market\]\(node:\d+\)$/);
  await expect(inHook).toHaveText(text);

  // Nothing is said to an Audience: the warning would tell it that the Node is not Public.
  const viewAs = page.getByRole("group", { name: "View as", exact: true }).getByRole("combobox", { name: /^View as/ });
  await viewAs.selectOption({ label: "Aldric" });
  await expect(hook).toBeVisible();
  await expect(inHook).toHaveCount(0);
  await viewAs.selectOption("");
  await expect(inHook).toHaveText(text);

  // Once everyone knows the Node there is nothing to warn about, and Undo brings both back.
  await selectNode(page, "Market");
  await nodeKnownBy(page).scope("Everyone").click();
  await expect(nodeKnownBy(page).badge).toHaveCount(0);
  await selectNode(page, "Aldric");
  await expect(hook).toHaveValue(/Market/);
  await expect(inHook).toHaveCount(0);
  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(inHook).toHaveText(text);

  // Without the mention it goes too. A trait is public text as well, and so is a secret that everyone knows.
  await hook.fill("A trader.");
  await expect(inHook).toHaveCount(0);
  await traits.fill("Owes @Mark");
  await suggestions.getByRole("button", { name: "Market", exact: true }).click();
  await expect(inTraits).toHaveText(text);
  await traits.fill("");
  await expect(inTraits).toHaveCount(0);
  await section(page).locator("summary").click();
  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  await secret(page, 1).fill("He robs @Mark");
  await suggestions.getByRole("button", { name: "Market", exact: true }).click();
  await expect(secret(page, 1)).toHaveValue(/node:\d+/);
  const notes = page.getByRole("note", { name: /^Nodes that are not Public, named in/ });
  await expect(notes).toHaveCount(0);
  await known(page, 1).scope("Everyone").click();
  const inSecret = page.getByRole("note", { name: "Nodes that are not Public, named in secret 1", exact: true });
  await expect(inSecret).toHaveText(text);
  await viewAs.selectOption({ label: "Aldric" });
  await expect(secret(page, 1)).toBeVisible();
  await expect(notes).toHaveCount(0);
  await viewAs.selectOption("");
  await expect(inSecret).toHaveText(text);
  await known(page, 1).scope("Nobody").click();
  await expect(notes).toHaveCount(0);
});

/** The card's row for the Edge a mention made. */
function mentionRow(page: Page) {
  return page.locator("#index-card .edge-row", { hasText: "is mentioned" });
}

/** The label the canvas draws for that Edge, on one line, or null when it is not drawn. */
async function mentionLabel(page: Page): Promise<string | null> {
  const edge = (await readCanvas(page, "graph"))?.edges.find((e) => /is\s+mentioned/.test(e.label));
  return edge ? edge.label.replace(/\s+/g, " ") : null;
}

/** Picks Harbour for the mention being typed. */
async function pickHarbour(page: Page) {
  await page.getByRole("listbox", { name: "Mention suggestions" }).getByRole("button", { name: "Harbour", exact: true }).click();
}

/** Market's secret names Harbour, and Aldric knows it and hides it. The seeded World has no Edge between Market and Harbour. */
async function marketNamesHarbour(app: AppSession) {
  const page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Market");
  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  await secret(page, 1).fill("It is run from @Harb");
  await pickHarbour(page);
  await expect(secret(page, 1)).toHaveValue(/node:\d+/);
  await expect(mentionRow(page)).toContainText("Known by nobody in the World.");
  await known(page, 1).scope("Only these").click();
  await known(page, 1).knower("Aldric").click();
  await expect(summary(page, 1)).toHaveText("Known by Aldric.");
  await known(page, 1).hiding.click();
  await expect(summary(page, 1)).toHaveText("Known by Aldric. They are hiding it.");
}

/** The classes the canvas gives that Edge, or null when it is not drawn. */
async function mentionClasses(page: Page): Promise<string[] | null> {
  const edge = (await readCanvas(page, "graph"))?.edges.find((e) => /is\s+mentioned/.test(e.label));
  return edge ? edge.classes : null;
}

test("a secret goes through every level, and its row, its link and the canvas say each one", { annotation: SOURCE }, async ({ app }) => {
  let page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Market");
  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  await secret(page, 1).fill("It is run from @Harb");
  await pickHarbour(page);
  await expect(secret(page, 1)).toHaveValue(/node:\d+/);
  const field = known(page, 1);
  const row = mentionRow(page);

  // A new secret is known to nobody.
  await expect(field.scope("Nobody")).toBeChecked();
  await expect(field.summary).toHaveText(NOBODY);
  await expect(field.badge).toHaveText("[Unknown]");
  await expect(field.hiding).toHaveCount(0);
  await expect(field.knowers).toHaveCount(0);
  await expect(row).toContainText(NOBODY);
  // The link has the level of its secret as its badge, as any Edge does.
  const linkBadge = row.locator(".audience-badge");
  await expect(linkBadge).toHaveText("[Unknown]");
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned (unknown)");

  await field.scope("Only these").click();
  await expect(field.summary).toHaveText(PICK_SOMEONE);
  await expect(field.badge).toHaveText("[Unknown]");
  await field.knower("Aldric").click();
  await expect(field.summary).toHaveText("Known by Aldric.");
  await expect(field.hiding).not.toBeChecked();
  await expect(field.badge).toHaveText("[Little known]");
  await expect(row).toContainText("Known by Aldric.");
  await expect(linkBadge).toHaveText("[Little known]");
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned (little known)");

  await field.hiding.click();
  await expect(field.summary).toHaveText("Known by Aldric. They are hiding it.");
  await expect(field.badge).toHaveText("[Secret]");
  await expect(linkBadge).toHaveText("[Secret]");
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned (secret)");

  await field.scope("Everyone").click();
  await expect(field.summary).toHaveText("Known to everyone.");
  await expect(field.badge).toHaveCount(0);
  await expect(field.knowers).toHaveCount(0);
  await expect(row).toContainText("Known to everyone.");
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned");
  // It still follows its secret, so there is nothing to change on the Edge.
  await expect(linkBadge).toHaveCount(0);
  await expect(row).toContainText(FROM_MARKET);
  await expect(row.getByRole("group", { name: "Known by", exact: true })).toHaveCount(0);

  // One Undo takes back one choice.
  await page.getByRole("button", { name: "Undo: Edit Node Market", exact: true }).click();
  await expect(field.badge).toHaveText("[Secret]");
  await expect(field.hiding).toBeChecked();
  await page.getByRole("button", { name: "Undo: Edit Node Market", exact: true }).click();
  await expect(field.badge).toHaveText("[Little known]");
  await page.getByRole("button", { name: "Redo: Edit Node Market", exact: true }).click();
  await expect(field.badge).toHaveText("[Secret]");

  await app.relaunch();
  page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Market");
  await expect(known(page, 1).badge).toHaveText("[Secret]");
  await expect(known(page, 1).summary).toHaveText("Known by Aldric. They are hiding it.");
});

test("a choice made right after typing, and each of two quick ones, is a step of its own", { annotation: { type: "source", description: "src/Nodes.tsx" } }, async ({ app }) => {
  const page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Market");
  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  await secret(page, 1).fill("It sells stolen goods.");
  await expect(known(page, 1).badge).toHaveText("[Unknown]");
  await selectNode(page, "Aldric");
  await openSecrets(page, "Market");
  const field = known(page, 1);
  const undo = page.getByRole("button", { name: "Undo: Edit Node Market", exact: true });

  // Nothing here waits for a save.
  await secret(page, 1).fill("It sells poison.");
  await field.scope("Only these").click();
  await field.knower("Aldric").click();
  await field.hiding.click();
  await expect(field.badge).toHaveText("[Secret]");

  await undo.click();
  await expect(field.badge).toHaveText("[Little known]");
  await expect(field.summary).toHaveText("Known by Aldric.");
  await undo.click();
  await expect(field.badge).toHaveText("[Unknown]");
  await expect(secret(page, 1)).toHaveValue("It sells poison.");
  await undo.click();
  await expect(secret(page, 1)).toHaveValue("It sells stolen goods.");
  await expect(field.badge).toHaveText("[Unknown]");
});

test("a choice that is not saved yet outlives a save of the card, and one on a blank secret is kept for its text", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await aldricWithTwoSecrets(app);
  await known(page, 2).scope("Only these").click();
  await expect(summary(page, 2)).toHaveText(PICK_SOMEONE);

  // The badge of the other secret changes only once the save has answered.
  await known(page, 1).hiding.click();
  await expect(known(page, 1).badge).toHaveText("[Secret]");
  await expect(known(page, 2).scope("Only these")).toBeChecked();
  await expect(summary(page, 2)).toHaveText(PICK_SOMEONE);
  await expect(known(page, 2).badge).toHaveText("[Unknown]");
  await secret(page, 2).fill("He gambles badly.");
  await known(page, 2).knower("Market").click();
  await expect(known(page, 2).badge).toHaveText("[Little known]");

  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  // While it is blank no save answers, and only the engine says a level, so it has no badge.
  await expect(summary(page, 3)).toHaveText(NOBODY);
  await expect(known(page, 3).badge).toHaveCount(0);
  await known(page, 3).scope("Only these").click();
  await known(page, 3).knower("Market").click();
  await known(page, 3).hiding.click();
  await expect(summary(page, 3)).toHaveText("Known by Market. They are hiding it.");
  await expect(known(page, 3).badge).toHaveCount(0);
  await secret(page, 3).fill("He limps.");
  await expect(known(page, 3).badge).toHaveText("[Secret]");
  await selectNode(page, "Market");
  await openSecrets(page, "Aldric");
  await expect(secret(page, 2)).toHaveValue("He gambles badly.");
  await expect(secret(page, 3)).toHaveValue("He limps.");
  await expect(summary(page, 3)).toHaveText("Known by Market. They are hiding it.");
  await expect(known(page, 1).badge).toHaveText("[Secret]");
  await expect(known(page, 2).badge).toHaveText("[Little known]");
});

/** Where the field would be, a secret link's row says which secret sets its Known by. */
const FROM_MARKET = 'Its Known by comes from its secret: secret 1 on "Market".';

const EDGES_SOURCE = { type: "source", description: "src/Edges.tsx" };

test("a mention in a secret makes a link with the level of its secret, and a public mention opens it", { annotation: EDGES_SOURCE }, async ({ app }) => {
  const page = app.page;
  await marketNamesHarbour(app);
  const row = mentionRow(page);
  const badge = row.locator(".audience-badge");
  const picker = row.getByRole("group", { name: "Known by", exact: true });

  await expect(badge).toHaveText("[Secret]");
  await expect(row).toContainText("Known by Aldric.");
  await expect(row).toContainText(FROM_MARKET);
  await expect(picker).toHaveCount(0);
  // The other end's card names Market too, since the secret is not on that card.
  await selectNode(page, "Harbour");
  await expect(row).toContainText(FROM_MARKET);
  await selectNode(page, "Market");
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned (secret)");

  await page.getByLabel("Hook", { exact: true }).fill("Close to @Harb");
  await pickHarbour(page);
  await expect(badge).toHaveCount(0);
  await expect(picker).toContainText("Known to everyone.");
  await expect(row).toHaveCount(1);
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned");

  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(badge).toHaveText("[Secret]");
  await expect(row).toContainText("Known by Aldric.");
});

test("View as shows a secret link only to an Audience that knows its secret, and never who else does", { annotation: EDGES_SOURCE }, async ({ app }) => {
  const page = app.page;
  await marketNamesHarbour(app);
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned (secret)");
  const viewAs = page.getByRole("group", { name: "View as", exact: true });
  const audience = viewAs.getByRole("combobox", { name: /^View as/ });
  const card = page.locator("#index-card");
  const bar = page.getByRole("region", { name: "Selected Edge" });
  await tapEdge(page, "mentioned");
  await expect(bar.locator(".audience-badge")).toHaveText("[Secret]");

  // The Cult knows `rules` and nothing of the secret: the link is all that it is left out of.
  await audience.selectOption({ label: "Cult of the Seven" });
  await expect(viewAs.getByRole("button", { name: "1 hidden" })).toBeVisible();
  await expect(card.locator(".edge-row")).toHaveCount(1);
  await expect(card.locator(".edge-row")).toContainText("trades at");
  await expect.poll(() => mentionLabel(page)).toBeNull();

  // Aldric knows the secret, and not `rules`.
  await audience.selectOption({ label: "Aldric" });
  await expect(viewAs.getByRole("button", { name: "1 hidden" })).toBeVisible();
  await expect(mentionRow(page)).toHaveCount(1);
  // The row says the link's level, and neither who knows it nor which secret it comes from.
  await expect(mentionRow(page).locator(".audience-badge")).toHaveText("[Secret]");
  await expect(card).not.toContainText("Known by");
  await expect(mentionRow(page)).not.toContainText("its secret");
  for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
    await viewAs.getByRole("radio", { name: choice, exact: true }).check();
    await expect(bar).toHaveCount(0);
    await expect.poll(() => mentionLabel(page)).toBe("is mentioned (secret)");
    expect(await mentionClasses(page)).toContain("secret");
    await tapEdge(page, "mentioned");
    await expect(bar).toContainText("is mentioned");
    await expect(bar.locator(".audience-badge")).toHaveText("[Secret]");
  }
  // An ordinary Edge that Aldric does not know says its level too while ghosting draws it: `rules` is the Cult's.
  await selectNode(page, "Aldric");
  await tapEdge(page, "rules");
  await expect(bar).toContainText("rules");
  await expect(bar.locator(".audience-badge")).toHaveText("[Little known]");
});

test("View as shows a secret that everyone knows, with its link, and neither has a badge", { annotation: SOURCE }, async ({ app }) => {
  const page = app.page;
  await marketNamesHarbour(app);
  await known(page, 1).scope("Everyone").click();
  await expect(known(page, 1).badge).toHaveCount(0);
  const add = section(page).getByRole("button", { name: "Add Secret", exact: true });
  await add.click();
  await secret(page, 2).fill("It sells stolen goods.");
  await expect(known(page, 2).badge).toHaveText("[Unknown]");
  await selectNode(page, "Aldric");
  await openSecrets(page, "Market");

  await page
    .getByRole("group", { name: "View as", exact: true })
    .getByRole("combobox", { name: /^View as/ })
    .selectOption({ label: "Cult of the Seven" });

  await expect(add).toHaveCount(0);
  await expect(secret(page, 1)).toHaveValue(/^It is run from/);
  await expect(secret(page, 2)).toHaveCount(0);
  await expect(section(page).locator(".audience-badge")).toHaveCount(0);
  await expect(mentionRow(page)).toHaveCount(1);
  await expect.poll(() => mentionLabel(page)).toBe("is mentioned");
});

const HAS_SECRETS_SOURCE = { type: "source", description: "src/secrets.ts" };

/** The "Has secrets" badge of the open card, named by its question as every hint is. */
function cardBadge(page: Page) {
  return page.locator("#index-card").getByRole("button", { name: "What does Has secrets mean?", exact: true });
}

/** The "Has secrets" badges in the Nodes list. */
function listBadges(page: Page) {
  return page.locator("[data-node-item]").getByText("Has secrets", { exact: true });
}

function secretsFilter(page: Page) {
  return page.getByRole("checkbox", { name: "Only Nodes with a secret text on the card", exact: true });
}

/** What the canvas writes for each Node, in alphabetical order. */
async function canvasLabels(page: Page, kind: "graph" | "tree" = "graph"): Promise<string[]> {
  return ((await readCanvas(page, kind))?.nodes ?? []).map((n) => n.label ?? "").sort();
}

/** Market with one saved secret. The seeded World has four Nodes and no other secret. */
async function marketWithASecret(app: AppSession) {
  const page = app.page;
  await openSeededWorld(app);
  await openSecrets(page, "Market");
  await expect(cardBadge(page)).toHaveCount(0);
  await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
  await secret(page, 1).fill("It sells stolen goods.");
  await expect(cardBadge(page)).toBeVisible();
}

test("a Node with a secret has a badge and a filter finds it, until the last secret goes, and Undo brings it back", { annotation: HAS_SECRETS_SOURCE }, async ({ app }) => {
  const page = app.page;
  const items = page.locator("[data-node-item]");
  await marketWithASecret(app);
  await expect(listBadges(page)).toHaveCount(1);
  // The badge, the legend and the filter say that this is about the card's texts. The Node itself is Public.
  const note = "This card holds a secret text. The badge does not say who knows the Node.";
  // On the card it explains itself on keyboard focus. In the list it is no tab stop, so a long list stays quick to pass.
  const hint = cardBadge(page);
  const bubble = hint.locator(".vocab-hint-bubble");
  await expect(hint).toContainText("Has secrets");
  await expect(bubble).toBeHidden();
  await hint.focus();
  await expect(bubble).toBeVisible();
  await expect(bubble).toHaveText(note);
  await expect(hint).toHaveAccessibleDescription(note);
  await page.keyboard.press("Escape");
  await expect(bubble).toBeHidden();
  await expect(listBadges(page)).toHaveAttribute("title", note);
  await expect(listBadges(page)).not.toHaveAttribute("tabindex");
  await expect(page.getByRole("list", { name: "Legend" })).toContainText('"has secrets" in brackets: the card holds a secret text');
  await expect(items.filter({ has: page.getByText("Has secrets", { exact: true }) })).toContainText("Market");
  await selectNode(page, "Aldric");
  await expect(cardBadge(page)).toHaveCount(0);
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour", "Market (has secrets)"]);

  // The canvas keeps its focus, which holds no secret here.
  await secretsFilter(page).check();
  await expect(items).toHaveCount(1);
  await expect(items).toContainText("Market");
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Market (has secrets)"]);
  await secretsFilter(page).uncheck();
  await expect(items).toHaveCount(4);
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour", "Market (has secrets)"]);

  await openSecrets(page, "Market");
  await secretsFilter(page).check();
  await section(page).getByRole("button", { name: "Remove Secret 1", exact: true }).click();
  await page.getByRole("alertdialog", { name: "Confirm secret removal" }).getByRole("button", { name: "Yes, Remove Secret" }).click();
  await expect(cardBadge(page)).toHaveCount(0);
  await expect(items).toHaveCount(0);
  await expect(page.getByText("No Nodes with a secret text.", { exact: true })).toBeVisible();
  await expect(page.getByText("No Node in this view holds a secret text.", { exact: true })).toBeVisible();
  await expect.poll(() => canvasLabels(page)).toEqual(["Market"]);

  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(cardBadge(page)).toBeVisible();
  await expect(listBadges(page)).toHaveCount(1);
  await expect.poll(() => canvasLabels(page)).toEqual(["Market (has secrets)"]);
});

test("View as shows no has secrets badge and no filter, and lists every Node", { annotation: HAS_SECRETS_SOURCE }, async ({ app }) => {
  const page = app.page;
  await marketWithASecret(app);
  await selectNode(page, "Aldric");
  await secretsFilter(page).check();
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Market (has secrets)"]);
  const viewAs = page.getByRole("group", { name: "View as", exact: true });
  const audience = viewAs.getByRole("combobox", { name: /^View as/ });

  // The Cult knows `rules`, so it sees Harbour once the filter no longer applies.
  await audience.selectOption({ label: "Cult of the Seven" });
  await expect(secretsFilter(page)).toHaveCount(0);
  await expect(page.locator("[data-node-item]")).toHaveCount(4);
  await expect(listBadges(page)).toHaveCount(0);
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour", "Market"]);
  // While ghosting, the engine is asked for no Audience, but this is still not the DM's view.
  await viewAs.getByRole("radio", { name: /^Ghosted/ }).check();
  await selectNode(page, "Market");
  await expect(cardBadge(page)).toHaveCount(0);
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Market"]);
  await page.getByRole("radio", { name: "Tree", exact: true }).click();
  const outline = page.getByRole("tree", { name: "Tree outline" }).locator(".outline-title");
  await expect.poll(() => canvasLabels(page, "tree")).toEqual(["Market"]);
  await expect(outline).toHaveText(["Market"]);

  // Back in the DM's view the badges return, and so does the filter.
  await audience.selectOption("");
  await expect(secretsFilter(page)).toBeChecked();
  await expect(cardBadge(page)).toBeVisible();
  await expect.poll(() => canvasLabels(page, "tree")).toEqual(["Market (has secrets)"]);
  await expect(outline).toHaveText(["Market (has secrets)"]);
});

const LEVEL_SOURCE = { type: "source", description: "src/nodeList.ts" };

/** The level filter of the Nodes list, and its button for one level. */
function levelFilter(page: Page) {
  const group = page.getByRole("group", { name: "Filter by level", exact: true });
  return { group, level: (words: string) => group.getByRole("button", { name: words, exact: true }) };
}

/** Aldric stays Public, Harbour becomes Unknown, Market Little known and the Cult Secret. Ends on Aldric's card. */
async function oneNodeOfEachLevel(app: AppSession) {
  const page = app.page;
  const node = nodeKnownBy(page);
  await openSeededWorld(app);
  await selectNode(page, "Harbour");
  await makeUnknown(page);
  for (const title of ["Market", "Cult of the Seven"]) {
    await selectNode(page, title);
    await node.scope("Only these").click();
    await node.knower("Aldric").click();
    await expect(node.badge).toHaveText("Little known");
  }
  await node.hiding.click();
  await expect(node.badge).toHaveText("Secret");
  await selectNode(page, "Aldric");
}

test("the Nodes list is filtered by each level, together with the Label, the search and the secret text filter", { annotation: LEVEL_SOURCE }, async ({ app }) => {
  const page = app.page;
  const items = page.locator("[data-node-item]");
  const filter = levelFilter(page);
  await oneNodeOfEachLevel(app);
  await expect(filter.group.getByRole("button")).toHaveText(["Public", "Little known", "Secret", "Unknown"]);
  await expect(items).toHaveCount(4);

  // One level at a time. The canvas is not filtered: it says each level.
  for (const [level, title] of [
    ["Public", "Aldric"],
    ["Little known", "Market"],
    ["Secret", "Cult of the Seven"],
    ["Unknown", "Harbour"],
  ] as const) {
    await filter.level(level).click();
    await expect(filter.level(level)).toHaveAttribute("aria-pressed", "true");
    await expect(filter.group.locator("[aria-pressed='true']")).toHaveCount(1);
    await expect(items).toHaveCount(1);
    await expect(items.getByRole("button", { name: title, exact: true })).toBeVisible();
  }
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour (unknown)", "Market (little known)"]);

  // With a Label.
  const label = page.getByRole("group", { name: "Filter by Label" }).getByRole("button", { name: "Faction", exact: true });
  await label.click();
  await expect(items).toHaveCount(0);
  await expect(page.getByText("No Nodes with this Label and the level Unknown.", { exact: true })).toBeVisible();
  await filter.level("Secret").click();
  await expect(items).toHaveCount(1);
  await expect(items).toContainText("Cult of the Seven");
  await label.click();

  // With a search.
  const search = page.getByRole("searchbox", { name: "Search Nodes" });
  await search.fill("Market");
  await expect(page.getByText("No Nodes with the level Secret match.", { exact: true })).toBeVisible();
  await filter.level("Little known").click();
  await expect(items).toHaveCount(1);
  await expect(items).toContainText("Market");
  await search.fill("");

  // With the filter for secret texts: Market holds none.
  await expect(items).toHaveCount(1);
  await secretsFilter(page).check();
  await expect(page.getByText("No Nodes with the level Little known and a secret text.", { exact: true })).toBeVisible();
  await secretsFilter(page).uncheck();

  // The same level again turns the filter off.
  await filter.level("Little known").click();
  await expect(filter.group.locator("[aria-pressed='true']")).toHaveCount(0);
  await expect(items).toHaveCount(4);
});

test("a Node leaves the level's list when its level changes, and opening the card of another level ends the filter", { annotation: LEVEL_SOURCE }, async ({ app }) => {
  const page = app.page;
  const items = page.locator("[data-node-item]");
  const filter = levelFilter(page);
  const openCard = page.getByRole("button", { name: "Open Full Card", exact: true });
  await oneNodeOfEachLevel(app);

  await filter.level("Unknown").click();
  await selectNode(page, "Harbour");
  // The card of a listed Node opens without a change.
  await expect.poll(() => canvasLabels(page)).toContain("Harbour (unknown)");
  await openCard.click();
  await expect(filter.level("Unknown")).toHaveAttribute("aria-pressed", "true");
  await expect(items).toHaveCount(1);

  await nodeKnownBy(page).scope("Everyone").click();
  await expect(items).toHaveCount(0);
  await expect(page.getByText("No Nodes with the level Unknown.", { exact: true })).toBeVisible();
  // Its card stays open. Opened from the canvas, it is listed again, because the filter goes.
  await openCard.click();
  await expect(filter.level("Unknown")).toHaveAttribute("aria-pressed", "false");
  await expect(items).toHaveCount(4);

  await filter.level("Unknown").click();
  await expect(items).toHaveCount(0);
  await page.getByRole("button", { name: /^Undo/ }).click();
  await expect(items).toHaveCount(1);
  await expect(items).toContainText("Harbour");
});

test("View as shows the levels and no level filter, and the filter is on again afterwards", { annotation: LEVEL_SOURCE }, async ({ app }) => {
  const page = app.page;
  const items = page.locator("[data-node-item]");
  const filter = levelFilter(page);
  const legend = page.getByRole("list", { name: "Legend" });
  await oneNodeOfEachLevel(app);
  await filter.level("Little known").click();
  await expect(items).toHaveCount(1);
  await expect(legend).toContainText("Fine dashes, with the level in brackets: not known to everyone");
  await expect(legend).toContainText(NODE_LEGEND);

  const viewAs = page.getByRole("group", { name: "View as", exact: true });
  const audience = viewAs.getByRole("combobox", { name: /^View as/ });
  await audience.selectOption({ label: "Aldric" });
  await expect(filter.group).toHaveCount(0);
  // The list shows every Node again: a shorter one would say which are Little known.
  await expect(items).toHaveCount(4);
  await expect(legend).toContainText("Fine dashes, with the level in brackets: not known to everyone");
  await expect(legend).toContainText(NODE_LEGEND);
  await expect(legend).not.toContainText("has secrets");
  const marked = async () =>
    ((await readCanvas(page, "graph"))?.nodes ?? []).filter((n) => n.classes.includes("not-public")).map((n) => n.title).sort();
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Market (little known)"]);
  expect(await marked()).toEqual(["Market"]);
  // Another Audience knows neither, and the first one has the same marks when it is chosen again.
  await audience.selectOption({ label: "Cult of the Seven" });
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric"]);
  await audience.selectOption({ label: "Aldric" });
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Market (little known)"]);
  // Ghosted adds what Aldric does not know, with its level.
  await viewAs.getByRole("radio", { name: /^Ghosted/ }).check();
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour (unknown)", "Market (little known)"]);
  expect(await marked()).toEqual(["Harbour", "Market"]);

  await audience.selectOption("");
  await expect(filter.level("Little known")).toHaveAttribute("aria-pressed", "true");
  await expect(items).toHaveCount(1);
  await expect.poll(() => canvasLabels(page)).toEqual(["Aldric", "Harbour (unknown)", "Market (little known)"]);
  await expect(legend).toContainText(NODE_LEGEND);
});

test.describe("the has secrets filter and semantic zoom", () => {
  // King Aldric funds Lord Mire, who holds Mire Keep and lies in Ashford, four containers deep.
  test.use({ scenario: "hierarchy" });

  test("zooming out folds only into Nodes the filter draws, so a Node whose container is left out stays with its Edge", { annotation: { type: "source", description: "src/collapseCanvas.ts" } }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    for (const title of ["Lord Mire", "Mire Keep"]) {
      await openSecrets(page, title);
      await section(page).getByRole("button", { name: "Add Secret", exact: true }).click();
      await secret(page, 1).fill("It is watched.");
      await expect(cardBadge(page)).toBeVisible();
    }
    // Read when the canvas is built, so zoom applies at once.
    await page.emulateMedia({ reducedMotion: "reduce" });
    await selectNode(page, "King Aldric");
    await page.getByRole("radio", { name: "All", exact: true }).click();
    // Ashford holds Lord Mire and no secret, so it is loaded and then left out by the filter.
    await expect.poll(() => canvasLabels(page)).toContain("Ashford");
    await expect.poll(() => canvasLabels(page)).toContain("Mire Keep (has secrets)");
    await secretsFilter(page).check();
    await expect.poll(() => canvasLabels(page)).toEqual(["King Aldric", "Lord Mire (has secrets)", "Mire Keep (has secrets)"]);

    // Down to the minimum zoom, where every level that can fold has folded.
    const zoom = async () => (await readCanvas(page, "graph"))!.zoom;
    let before: number;
    do {
      before = await zoom();
      await page.getByRole("button", { name: "Zoom out", exact: true }).click();
    } while ((await zoom()) < before);

    const canvas = (await readCanvas(page, "graph"))!;
    expect(canvas.nodes.filter((n) => n.classes.includes("folded")).map((n) => n.title)).toEqual(["Mire Keep"]);
    expect(canvas.nodes.find((n) => n.title === "Lord Mire")?.label).toBe("Lord Mire (has secrets)\n(+1 inside)");
    const funds = canvas.edges.filter((e) => e.label === "funds");
    expect(funds).toHaveLength(1);
    expect(funds[0].classes).not.toContain("folded");
    // A stand-in line to a hub that is not drawn would raise a page error, and the harness fails the test on any.
  });
});
