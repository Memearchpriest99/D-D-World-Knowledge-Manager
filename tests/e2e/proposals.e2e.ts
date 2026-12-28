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

  test("each control on a proposal takes keyboard focus under its own name, and View as draws no proposals", { annotation: SOURCE }, async ({ app }) => {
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
