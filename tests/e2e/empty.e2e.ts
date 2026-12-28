// The empty states of the World screen (ticket 06): the first-step prompt in a blank World, the pointing hint when
// nothing is selected, one primary action in the sidebar, and Stubs shown only when there are some.
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { closeSettings, openSettings } from "./helpers";

const SOURCE = { type: "source", description: "src/emptyStates.ts" };

// Opens the start screen and creates a blank World, as the onboarding spec does.
async function createBlankWorld(app: AppSession, name: string) {
  const { page } = app;
  await page.waitForSelector("main.start", { timeout: 30_000 });
  await page.getByRole("textbox", { name: "World name" }).fill(name);
  await page.getByRole("button", { name: "Create World" }).click();
  await page.waitForSelector(".world", { timeout: 30_000 });
}

test.describe("empty states", () => {
  test("a blank World offers the first step in the list and on the canvas, and the card area points at them", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Quietvale");
    const sidebar = page.getByRole("complementary", { name: "Sidebar" });
    const canvas = page.getByRole("main", { name: "Canvas" });
    const card = page.getByRole("region", { name: "Index card" });
    const newNode = page.locator("#new-node-title");

    await expect(sidebar.getByText("This World has no Nodes yet.")).toBeVisible();
    await expect(sidebar.getByRole("button", { name: "Create your first Node" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Create your first Node" })).toBeVisible();
    await expect(card.getByText("Create your first Node in the sidebar to open its index card.")).toBeVisible();
    // No Nodes means no Stubs heading.
    await expect(page.getByRole("heading", { name: "Stubs", exact: true })).toHaveCount(0);

    // Activating the list prompt focuses the New Node field.
    await sidebar.getByRole("button", { name: "Create your first Node" }).click();
    await expect(newNode).toBeFocused();

    // The canvas prompt does the same.
    await canvas.getByRole("button", { name: "Create your first Node" }).click();
    await expect(newNode).toBeFocused();

    // Ctrl+N still focuses the field from anywhere in the World screen.
    await page.locator("body").click({ position: { x: 1, y: 1 } });
    await page.keyboard.press("Control+n");
    await expect(newNode).toBeFocused();
  });

  test("the canvas offers the same first step in Tree mode of a blank World", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Quietvale Tree");
    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    const canvas = page.getByRole("main", { name: "Canvas" });
    await expect(canvas.getByRole("button", { name: "Create your first Node" })).toBeVisible();
    await expect(canvas.getByText("No containment links yet.")).toHaveCount(0);
  });

  test("a Node created in a blank World replaces the prompt, and its Stub appears in a Stubs section", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Quietvale Stub");
    const sidebar = page.getByRole("complementary", { name: "Sidebar" });
    await expect(page.getByRole("heading", { name: "Stubs", exact: true })).toHaveCount(0);

    await page.locator("#new-node-title").fill("Quillmarsh");
    await sidebar.getByRole("button", { name: "Create Node" }).click();

    await expect(sidebar.getByText("This World has no Nodes yet.")).toHaveCount(0);
    await expect(sidebar.getByRole("button", { name: "Create your first Node" })).toHaveCount(0);
    await expect(sidebar.getByRole("heading", { name: "Stubs", exact: true })).toBeVisible();
    await expect(sidebar.getByRole("button", { name: "Quillmarsh", exact: true }).first()).toBeVisible();
  });

  test("with Nodes but none selected, the card area points at the list and canvas", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const page = app.page;
    const card = page.getByRole("region", { name: "Index card" });
    await expect(card.getByText("Select a Node in the list or on the canvas to open its index card.")).toBeVisible();
    await expect(page.getByRole("complementary", { name: "Sidebar" }).getByRole("button", { name: "Create your first Node" })).toHaveCount(0);
    await expect(page.getByText("Select a Node to open its index card.")).toHaveCount(0);
  });

  test("Create Node is the only primary-styled button in the sidebar", { annotation: SOURCE }, async ({ app }) => {
    await openSeededWorld(app);
    const sidebar = app.page.getByRole("complementary", { name: "Sidebar" });
    await expect(sidebar.locator("button.primary")).toHaveCount(1);
    await expect(sidebar.locator("button.primary")).toHaveText("Create Node");
    // The secondary buttons (the Node rows) do not share the primary fill.
    const fills = await sidebar.locator("button").evaluateAll((buttons) =>
      buttons.map((b) => ({ primary: b.classList.contains("primary"), background: getComputedStyle(b).backgroundColor })),
    );
    const primary = fills.find((f) => f.primary);
    expect(primary).toBeDefined();
    const secondary = fills.filter((f) => !f.primary);
    expect(secondary.length).toBeGreaterThan(0);
    for (const f of secondary) expect(f.background).not.toBe(primary!.background);
  });
});

// Onboarding is removed until Guides exist (ADR 0037): a new World opens blank, with or without AI.
const GPU = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };
const SMALL_GPU = { name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true };

/** Nothing of the onboarding panel is on screen: the panel, its mode list, its checklist or its stage text. */
async function expectNoOnboarding(app: AppSession) {
  const { page } = app;
  await expect(page.getByRole("region", { name: "Onboarding", exact: true })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Start your World" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Start blank" })).toHaveCount(0);
  await expect(page.getByLabel("Onboarding checklist")).toHaveCount(0);
  await expect(page.getByLabel("Onboarding stage")).toHaveCount(0);
  await expect(page.getByText(/Stage \d+ of \d+/)).toHaveCount(0);
  // The three modes, and the first stage of each.
  for (const name of ["Conversational", "Top-Down", "Bottom-Up", "Open conversation", "Cosmology", "Starting town"]) {
    await expect(page.getByText(name, { exact: true })).toHaveCount(0);
  }
}

/** The new World is blank and shows no onboarding, and still shows none once its first Node is made. The panel was
 * mounted a moment after the World screen, so a check made only at once could pass too early. */
async function expectBlankStart(app: AppSession) {
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sidebar" });
  await expect(sidebar.getByText("This World has no Nodes yet.")).toBeVisible();
  await expect(page.locator("[data-node-item]")).toHaveCount(0);
  await expectNoOnboarding(app);

  await page.locator("#new-node-title").fill("Quillmarsh");
  await sidebar.getByRole("button", { name: "Create Node" }).click();
  await expect(page.locator("[data-node-item]").getByRole("button", { name: "Quillmarsh", exact: true })).toBeVisible();
  await expectNoOnboarding(app);
}

test.describe("a new World with AI on", () => {
  test.use({ fakeAi: { devices: [GPU] } });

  test("opens blank, with no onboarding panel, mode list or stage text", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Brightmoor");
    // The mode list was offered only once AI was ready, so wait for that before looking.
    await openSettings(page);
    await expect(page.locator("#ai-settings > p[role=status]").first()).toContainText("AI is on:");
    await closeSettings(page);
    await expectBlankStart(app);
  });
});

test.describe("a new World with AI off", () => {
  test.use({ fakeAi: { devices: [SMALL_GPU] } });

  test("opens blank, with the AI banner but no onboarding panel, checklist or stage text", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Quietvale");
    await expect(page.getByRole("alert", { name: "AI unavailable" })).toBeVisible();
    await expectBlankStart(app);
  });
});
