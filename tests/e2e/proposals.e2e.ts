import { test, expect, openSeededWorld } from "./harness";
import { makeUnknown, nodeKnownBy, selectNode } from "./helpers";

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

  test("each control on a proposal takes keyboard focus under its own name, View as draws no proposals, and two rows with the same words keep their own Known by", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    // Swap and Dismiss take focus. Accept is disabled until a Predicate is typed, so it is checked for its name and state.
    for (const name of ["Swap Direction of Lord Mire → The Far Isles", "Dismiss proposal Lord Mire → The Far Isles"]) {
      const control = page.getByRole("button", { name, exact: true });
      await control.focus();
      await expect(control, `${name} takes focus`).toBeFocused();
    }
    const accept = page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles", exact: true });
    await expect(accept).toBeDisabled();

    // Proposals name Nodes and Edges an Audience may not know, so the card leaves the section out (ADR 0034).
    const viewAs = page.getByRole("group", { name: "View as", exact: true });
    const audience = viewAs.getByRole("combobox", { name: /^View as/ });
    const proposals = page.locator("#index-card details.proposals");
    await audience.selectOption({ label: "King Aldric" });
    for (const choice of ["Hidden", "Ghosted (dashed and faded)"]) {
      await viewAs.getByRole("radio", { name: choice, exact: true }).check();
      await expect(proposals).toHaveCount(0);
      await expect(page.locator("#index-card")).toBeVisible();
    }
    await audience.selectOption({ label: "DM (everything)" });
    await expect(proposals).toBeVisible();
    await expect(accept).toBeVisible();

    // A second Node gets the title of the first, so two rows have the same words.
    await page.locator("#new-node-title").fill("Rockfall");
    await page.getByRole("complementary", { name: "Sidebar" }).getByRole("button", { name: "Create Node", exact: true }).click();
    await selectNode(page, "Session 12");
    // Not exact: the label wraps the text area, so Playwright reads the typed text as part of the label.
    const traits = page.getByLabel(/^Traits \(one per line\)/);
    await expect(traits).toHaveValue(/@\[Lord Mire\]/);
    const bullets = await traits.inputValue();
    const mire = bullets.match(/@\[Lord Mire\]\(node:\d+\)/)![0];
    await traits.fill(`${bullets}\n${mire} rode to @Rockf`);
    await page.getByRole("listbox", { name: "Mention suggestions" }).getByRole("button", { name: "Rockfall", exact: true }).click();
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → Rockfall", exact: true })).toBeVisible();
    await selectNode(page, "Rockfall");
    await page.locator("#index-card .card-title").fill("The Far Isles");
    await selectNode(page, "Session 12");
    const rows = page.locator("li.proposal-row").filter({ has: accept });
    await expect(rows).toHaveCount(2);
    const scope = (n: number, words: string) =>
      rows.nth(n).getByRole("radio", { name: `${words}, Lord Mire → The Far Isles`, exact: true });
    await expect(scope(0, "Everyone")).toBeChecked();
    await expect(scope(1, "Everyone")).toBeChecked();
    await scope(1, "Nobody").click();
    await expect(scope(1, "Nobody")).toBeChecked();
    await expect(scope(0, "Everyone")).toBeChecked();
  });

  test("a dismissed proposal stays dismissed after the Session Log is reopened",{ annotation: SOURCE }, async ({ app }) => {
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

test.describe("Model-assisted Session Log proposals", () => {
  // The default fake GPU fits a model, so AI is on. The fake answers within the engine's schema: the first
  // candidate pair in mention order with the Predicate "fake predicate", and the first candidate Edge to end.
  test("an AI-suggested Edge is accepted and undone, and an AI-suggested flip is rejected", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    await page.getByRole("button", { name: "Suggest with AI" }).click();

    const edge = page.getByRole("group", { name: "AI-suggested Edge: Lord Mire fake predicate The Far Isles" });
    await expect(edge).toContainText("AI-suggested");
    const flip = page.getByRole("group", { name: /^AI-suggested: mark past: / }).first();
    await expect(flip).toContainText("AI-suggested");
    const flipName = (await flip.getAttribute("aria-label"))!;

    // Rejecting hides the suggestion and writes nothing; the mention-based row stays.
    await flip.getByRole("button", { name: `Reject ${flipName}` }).click();
    await expect(page.getByRole("group", { name: flipName })).toHaveCount(0);
    await expect(page.getByRole("status").filter({ hasText: "AI suggestion rejected." })).toBeVisible();
    await expect(page.getByRole("button", { name: `Mark Past: ${flipName.replace("AI-suggested: mark past: ", "")}` })).toBeVisible();

    // Accepting creates the Edge through the shared write path, so Undo takes it back.
    await edge.getByRole("button", { name: "Accept AI-suggested Edge: Lord Mire fake predicate The Far Isles" }).click();
    await expect(page.getByRole("status").filter({ hasText: "Edge created: Lord Mire fake predicate The Far Isles" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toHaveCount(0);
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toBeVisible();
  });
});

test.describe("Session Log proposals without AI", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("the mention-based proposals show as before and nothing offers AI", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await expect(page.getByRole("alert", { name: "AI unavailable" })).toBeVisible();
    await selectNode(page, "Session 12");
    await expect(page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Suggest with AI" })).toHaveCount(0);
    await expect(page.getByText("AI-suggested")).toHaveCount(0);
  });
});

test.describe("Session Log proposals: Mark All Past and Convert", () => {
  test("Mark All Past turns every current Edge of the focus past, and Undo restores them", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    // Lord Mire's current Edges (funds, trades with, located in, is seat of) are offered; the past alliance is not.
    const markAll = page.getByRole("button", { name: /^Mark All Past: \d+ Edges of Lord Mire$/ });
    await expect(markAll).toBeVisible();
    const count = Number((await markAll.getAttribute("aria-label"))!.match(/: (\d+) Edges/)![1]);
    expect(count).toBeGreaterThan(1);
    await markAll.click();
    await expect(page.getByRole("status").filter({ hasText: `Marked ${count} Edges past` })).toBeVisible();
    await expect(markAll).toHaveCount(0);

    await selectNode(page, "King Aldric");
    const funds = page.locator('section[aria-label="Edges"] li', { hasText: "funds" }).getByLabel(/^Time State for edge/);
    await expect(funds).toHaveValue("past");

    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(funds).toHaveValue("current");
    await selectNode(page, "Session 12");
    await expect(page.getByRole("button", { name: `Mark All Past: ${count} Edges of Lord Mire` })).toBeVisible();
  });

  test("Convert turns a Session Log into a Historical Event, and the Convert proposal then disappears", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    const card = page.getByRole("group", { name: "Convert This Session into a Historical Event" });
    await expect(card).toBeVisible();
    await card.getByLabel("Title", { exact: true }).fill("Voyage to the Far Isles");
    await card.getByRole("button", { name: "Convert", exact: true }).click();
    await expect(page.getByRole("status").filter({ hasText: "Historical Event created: Voyage to the Far Isles" })).toBeVisible();
    await expect(card).toHaveCount(0);

    // Reopening the log keeps the proposal hidden: the Historical Event's "recorded in" Edge is the proof.
    await selectNode(page, "King Aldric");
    await selectNode(page, "Session 12");
    await expect(page.getByRole("group", { name: "Convert This Session into a Historical Event" })).toHaveCount(0);
    await expect(page.locator("[data-node-item]").getByRole("button", { name: "Voyage to the Far Isles", exact: true })).toBeVisible();
  });
});

// Nodes that are not Public in the log (ADR 0034, secrets-and-knowers ticket 07, known-by tickets 06 and 09). The seeded World has no Edge between Lord Mire and
// The Far Isles, which Session 12 names together, and no Known by list.
test.describe("Session Log proposals with Nodes that are not Public", () => {
  test("an Edge to a Node that is not Public starts with those who know both, and is accepted as the row shows it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    const pair = "Lord Mire → The Far Isles";
    const accept = page.getByRole("button", { name: `Accept new Edge ${pair}`, exact: true });
    const row = page.locator("li.proposal-row").filter({ has: accept });
    const acceptAi = row.getByRole("button", { name: "Accept AI-suggested Edge: Lord Mire fake predicate The Far Isles" });
    const knownBy = row.getByRole("group", { name: "Known by", exact: true });
    const line = knownBy.locator("p.known-by-summary");
    const scope = (words: string) => knownBy.getByRole("radio", { name: `${words}, ${pair}`, exact: true });
    const aldric = knownBy.getByRole("checkbox", { name: `King Aldric knows ${pair}`, exact: true });
    const hiding = knownBy.getByRole("checkbox", { name: `They are hiding it, ${pair}`, exact: true });
    const predicate = row.getByLabel("Predicate", { exact: true });
    const warning = page.getByRole("note", { name: "Nodes that are not Public, named in this Session Log", exact: true });
    const edgeOf = (words: string) => page.locator("#index-card .edge-row", { hasText: words }).locator(".audience-badge");
    const isles = nodeKnownBy(page);

    // Both ends are Public: everyone knows the Edge, and the DM sees that before accepting.
    await selectNode(page, "Session 12");
    await expect(scope("Everyone")).toBeChecked();
    await expect(line).toHaveText("Known to everyone.");
    await expect(aldric).toHaveCount(0);
    await expect(warning).toHaveCount(0);

    // The Far Isles is King Aldric's secret, and Lord Mire is Public. Nothing has to be chosen.
    await selectNode(page, "The Far Isles");
    await isles.scope("Only these").click();
    await isles.knower("King Aldric").click();
    await isles.hiding.click();
    await expect(isles.summary).toHaveText("Known by King Aldric. They are hiding it.");
    await selectNode(page, "Session 12");
    await expect(warning).toContainText("This text names a Node that is not Public: The Far Isles.");
    await expect(line).toHaveText("Known by King Aldric. They are hiding it.");
    await expect(scope("Only these")).toBeChecked();
    await expect(aldric).toBeChecked();
    await expect(hiding).toBeChecked();
    await predicate.fill("sails to");
    await accept.click();
    await expect(page.getByRole("status").filter({ hasText: "Edge created: Lord Mire sails to The Far Isles" })).toBeVisible();
    await selectNode(page, "Lord Mire");
    await expect(edgeOf("sails to")).toHaveText("[Secret]");

    // One Undo takes the Edge back with who knows it, and the row starts again from the two ends.
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(page.locator("#index-card .edge-row", { hasText: "sails to" })).toHaveCount(0);
    await selectNode(page, "Session 12");
    await expect(line).toHaveText("Known by King Aldric. They are hiding it.");

    // The DM changes it. Only a choice that names nobody yet holds the two Accept buttons back.
    await page.getByRole("button", { name: "Suggest with AI" }).click();
    await predicate.fill("sails to");
    await expect(accept).toBeEnabled();
    await expect(acceptAi).toBeEnabled();
    await aldric.click();
    await expect(line).toHaveText("Pick at least one Node. Nothing is saved until you do.");
    await expect(accept).toBeDisabled();
    await expect(acceptAi).toBeDisabled();
    await aldric.click();
    await hiding.click();
    await expect(hiding).not.toBeChecked();
    await expect(line).toHaveText("Known by King Aldric.");
    await expect(accept).toBeEnabled();
    await acceptAi.click();
    await expect(page.getByRole("status").filter({ hasText: "Edge created: Lord Mire fake predicate The Far Isles" })).toBeVisible();
    await selectNode(page, "Lord Mire");
    await expect(edgeOf("fake predicate")).toHaveText("[Little known]");
  });

  test("an Edge to a Node nobody knows starts as known to nobody and is accepted without a choice", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "The Far Isles");
    await makeUnknown(page);
    await selectNode(page, "Session 12");
    const accept = page.getByRole("button", { name: "Accept new Edge Lord Mire → The Far Isles", exact: true });
    const row = page.locator("li.proposal-row").filter({ has: accept });
    await expect(row.locator("p.known-by-summary")).toHaveText("Known by nobody in the World. Only you know this.");
    await row.getByLabel("Predicate", { exact: true }).fill("sails to");
    await expect(accept).toBeEnabled();
    await accept.click();
    await expect(page.getByRole("status").filter({ hasText: "Edge created: Lord Mire sails to The Far Isles" })).toBeVisible();
    await selectNode(page, "Lord Mire");
    const edge = page.locator("#index-card .edge-row", { hasText: "sails to" });
    await expect(edge.locator(".audience-badge")).toHaveText("[Unknown]");
  });

  test("a Session Log that is not Public gives its Known by to the Event unless the switch is turned off", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Session 12");
    const card = page.getByRole("group", { name: "Convert This Session into a Historical Event" });
    const keep = card.getByRole("switch", { name: "Keep this Session Log's Known by", exact: true });
    const convert = async (title: string) => {
      await card.getByLabel("Title", { exact: true }).fill(title);
      await card.getByRole("button", { name: "Convert", exact: true }).click();
      await page.getByRole("button", { name: `Open Historical Event ${title}`, exact: true }).click();
      await expect(page.locator("#index-card .card-heading")).toHaveText(title);
    };
    const known = nodeKnownBy(page);
    await expect(card).toBeVisible();
    await expect(keep).toHaveCount(0);

    await known.scope("Only these").click();
    await known.knower("King Aldric").click();
    await expect(known.badge).toHaveText("Little known");
    await expect(keep).toBeChecked();
    await known.hiding.click();
    await expect(known.badge).toHaveText("Secret");
    await expect(keep).toBeChecked();
    await expect(card).toContainText(
      "On: the Event is known to those who know this Session Log, and hidden if the log is. Off: everyone knows the Event.",
    );
    await convert("The Hidden Voyage");
    await expect(known.badge).toHaveText("Secret");
    await expect(known.summary).toHaveText("Known by King Aldric. They are hiding it.");

    // One Undo takes the Event back, so the log can be converted again, this time in public.
    await page.getByRole("button", { name: /^Undo/ }).click();
    await selectNode(page, "Session 12");
    await expect(keep).toBeChecked();
    await keep.click();
    await expect(keep).not.toBeChecked();
    await convert("The Known Voyage");
    await expect(known.badge).toHaveCount(0);
    await expect(known.summary).toHaveText("Known to everyone.");
  });
});
