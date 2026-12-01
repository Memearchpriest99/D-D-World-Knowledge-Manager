import { test, expect, openSeededWorld, type AppSession } from "./harness";

const RTX = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };

// The fake embeds by shared words (crates/inference fake.rs): "Who rules Eldermarch?" retrieves Eldermarch
// (Node 1 in the hierarchy seed, score about 0.33), and "What do dragons eat?" shares no word with any Node
// (top score about 0.08), so a threshold of 0.15 answers the first and refuses the second.
const AI_ON = {
  devices: [RTX],
  assistantMinScore: 0.15,
  replies: { "assistant.answer": "The ruler is named in [1]." },
};

async function openAssistant(app: AppSession) {
  await openSeededWorld(app);
  await app.page.getByRole("button", { name: "Lore Assistant" }).click();
}

async function ask(app: AppSession, question: string) {
  const panel = app.page.locator(".lore-assistant");
  await panel.getByRole("textbox", { name: "Ask about your World" }).fill(question);
  await panel.getByRole("button", { name: "Ask", exact: true }).click();
}

test.describe("with AI on", () => {
  test.use({ fakeAi: AI_ON });

  test.beforeEach(async ({ app }) => {
    await openAssistant(app);
    // Answers need the search index; the seeded World has none until the backfill finishes.
    await expect(app.page.getByRole("status", { name: "Search index" })).toHaveText(/Search by meaning is ready/, {
      timeout: 30_000,
    });
  });

  test("a question gets an answer whose citation chip opens the cited Node", async ({ app }) => {
    await expect(app.page.getByRole("status", { name: "Assistant availability" })).toHaveCount(0);
    await ask(app, "Who rules Eldermarch?");

    const turn = app.page.getByRole("list", { name: "Conversation" }).getByRole("listitem").last();
    await expect(turn.locator(".assistant-answer")).toHaveText("The ruler is named in Eldermarch.");
    await expect(turn.getByRole("group", { name: "Cited" })).toContainText("Eldermarch");
    await turn.locator(".assistant-answer").getByRole("button", { name: "Eldermarch", exact: true }).click();
    await expect(app.page.locator("#index-card .card-title")).toHaveValue("Eldermarch");
  });

  test("a question the World cannot answer gets the refusal and no invented lore", async ({ app }) => {
    await ask(app, "What do dragons eat?");

    const turn = app.page.getByRole("list", { name: "Conversation" }).getByRole("listitem").last();
    await expect(turn.locator(".assistant-answer")).toHaveText("I don't have that in your world.");
    await expect(turn.locator(".citation")).toHaveCount(0);
  });

  test("including secrets is off by default and marked while on", async ({ app }) => {
    const panel = app.page.locator(".lore-assistant");
    const toggle = panel.getByRole("checkbox", { name: "Include DM Secrets in this conversation" });
    await expect(toggle).not.toBeChecked();
    await expect(app.page.getByRole("status", { name: "Secrets marking" })).toHaveCount(0);

    await toggle.check();
    await expect(app.page.getByRole("status", { name: "Secrets marking" })).toHaveText(
      "DM Secrets are included: answers in this conversation may reveal them.",
    );
    await expect(panel).toHaveClass(/secrets-included/);
    await ask(app, "Who rules Eldermarch?");
    await expect(panel.getByText("This answer could read DM Secrets.")).toBeVisible();

    await toggle.uncheck();
    await expect(app.page.getByRole("status", { name: "Secrets marking" })).toHaveCount(0);
    await expect(panel).not.toHaveClass(/secrets-included/);
  });
});

test.describe("with AI unavailable", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("the assistant explains why it cannot answer and shows keyword matches", async ({ app }) => {
    await openAssistant(app);
    await expect(app.page.getByRole("status", { name: "Assistant availability" })).toContainText(
      "The assistant needs AI, which is off.",
    );
    const panel = app.page.locator(".lore-assistant");
    await expect(panel.getByRole("checkbox", { name: "Include DM Secrets in this conversation" })).toBeDisabled();

    await ask(app, "salt roads");
    await expect(panel.locator(".lore-fallback")).toHaveText(
      "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.",
    );
    await panel.getByRole("list", { name: "Keyword matches" }).getByRole("button", { name: "Khazan", exact: true }).click();
    await expect(app.page.locator("#index-card .card-title")).toHaveValue("Khazan");
  });
});
