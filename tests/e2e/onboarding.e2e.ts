import { test, expect, openSeededWorld, type AppSession } from "./harness";

const SOURCE = { type: "source", description: "src/OnboardingPanel.tsx" };
const RTX = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };

const TURN = JSON.stringify({
  reply: "Who rules Harasia?",
  proposals: [
    { title: "Harasia", label: "City", hook: "A port city of glass towers.", traits: ["Merchant council"], links: [] },
    { title: "Lord Veyl", label: "Person", hook: "", traits: [], links: [{ predicate: "rules", target: "Harasia", containment: false }] },
    {
      title: "The Glass Harbour",
      label: "Dungeon/POI",
      hook: "",
      traits: [],
      links: [{ predicate: "located in", target: "Harasia", containment: true }],
    },
  ],
});
const REDO = JSON.stringify({
  title: "The Harbour Guild",
  label: "Faction",
  hook: "Dockworkers who run the harbour.",
  traits: [],
  links: [{ predicate: "based in", target: "Harasia", containment: false }],
});

async function createWorld(app: AppSession, name: string) {
  const { page } = app;
  await page.waitForSelector("main.start", { timeout: 30_000 });
  await page.getByRole("textbox", { name: "World name" }).fill(name);
  await page.getByRole("button", { name: "Create World" }).click();
  await page.waitForSelector("main.world", { timeout: 30_000 });
}

function nodeItem(app: AppSession, title: string) {
  return app.page.locator("[data-node-item]").getByRole("button", { name: title, exact: true });
}

test.describe("onboarding with AI", () => {
  test.use({ fakeAi: { devices: [RTX], replies: { "onboarding.turn": TURN, "onboarding.redo": REDO } } });

  test("a new World offers Conversational onboarding; proposals are accepted, edited or sent back, and accepts undo", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createWorld(app, "Brightmoor");
    const panel = page.getByRole("region", { name: "Onboarding" });
    await panel.getByRole("button", { name: "Conversational", exact: true }).click();
    await expect(panel.getByLabel("Onboarding stage")).toHaveText("Stage 1 of 1: Open conversation");
    await expect(panel.getByLabel("Onboarding conversation")).toContainText("Tell me about your world");

    await panel.getByRole("textbox", { name: "Your message" }).fill("A port city called Harasia, ruled by Lord Veyl.");
    await panel.getByRole("button", { name: "Send" }).click();
    await expect(panel.getByLabel("Onboarding conversation")).toContainText("Who rules Harasia?");
    const proposals = panel.getByRole("list", { name: "Proposals" });
    await expect(proposals.locator(":scope > li")).toHaveCount(3);
    // Proposing wrote nothing.
    await expect(page.locator("[data-node-item]")).toHaveCount(0);

    // Accept.
    const harasia = proposals.getByRole("listitem", { name: "Proposal Harasia" });
    await harasia.getByRole("button", { name: "Accept" }).click();
    await expect(harasia).toContainText("Accepted.");
    await expect(nodeItem(app, "Harasia")).toBeVisible();

    // Edit, then accept the edited version.
    const veyl = proposals.getByRole("listitem", { name: "Proposal Lord Veyl" });
    await veyl.getByRole("button", { name: "Edit" }).click();
    await veyl.getByRole("textbox", { name: "Title" }).fill("Lady Veyl");
    await veyl.getByRole("button", { name: "Accept edited" }).click();
    await expect(proposals.getByRole("listitem", { name: "Proposal Lady Veyl" })).toContainText("Accepted.");
    await expect(nodeItem(app, "Lady Veyl")).toBeVisible();
    await expect(nodeItem(app, "Lord Veyl")).toHaveCount(0);

    // Send back with a note: just that item is redone.
    const harbour = proposals.getByRole("listitem", { name: "Proposal The Glass Harbour" });
    await harbour.getByRole("button", { name: "Send back" }).click();
    await harbour.getByRole("textbox", { name: "Note" }).fill("make this a Faction");
    await harbour.getByRole("button", { name: "Redo with note" }).click();
    const guild = proposals.getByRole("listitem", { name: "Proposal The Harbour Guild" });
    await expect(guild).toContainText("Faction");
    await expect(proposals.locator(":scope > li")).toHaveCount(3);
    await expect(nodeItem(app, "The Harbour Guild")).toHaveCount(0);
    await guild.getByRole("button", { name: "Accept" }).click();
    await expect(nodeItem(app, "The Harbour Guild")).toBeVisible();

    // Accepting is undoable like any edit.
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(nodeItem(app, "The Harbour Guild")).toHaveCount(0);
    await expect(nodeItem(app, "Harasia")).toBeVisible();

    await panel.getByRole("button", { name: "Finish onboarding" }).click();
    await expect(panel).toHaveCount(0);
  });
});

test.describe("onboarding without a usable GPU", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("a new World is blank with a checklist of stage names and the banner; opening a World offers no onboarding", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createWorld(app, "Quietvale");
    await expect(page.getByRole("alert", { name: "AI unavailable" })).toBeVisible();
    const panel = page.getByRole("region", { name: "Onboarding" });
    const list = panel.getByLabel("Onboarding checklist");
    await expect(list.getByRole("group", { name: "Conversational" })).toBeVisible();
    await expect(list.getByRole("checkbox", { name: "Open conversation" })).toBeVisible();
    await expect(panel.getByRole("button", { name: "Conversational", exact: true })).toHaveCount(0);
    await expect(page.locator("[data-node-item]")).toHaveCount(0);
    await panel.getByRole("button", { name: "Done" }).click();
    await expect(panel).toHaveCount(0);

    // Onboarding is offered only at creation.
    await page.getByRole("button", { name: "Close World" }).click();
    await openSeededWorld(app);
    await expect(page.getByRole("region", { name: "Onboarding" })).toHaveCount(0);
  });
});
