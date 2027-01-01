import { readFileSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { makeUnknown, nodeKnownBy, selectNode } from "./helpers";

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

// The index line shows in meaning mode of the one search field (ticket 03); wait there until search by meaning is ready.
async function indexReady(app: AppSession) {
  await app.page.getByRole("radio", { name: "By meaning" }).check();
  await expect(app.page.getByRole("status", { name: "Search index" })).toHaveText(/Search by meaning is ready/, {
    timeout: 30_000,
  });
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
    await indexReady(app);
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

  // ADR 0034, amendment of 2026-12-30. The scripted reply cites Node 1, Eldermarch, whatever the model is sent, and the
  // citation shows only when Eldermarch was in what the model was given.
  // An edit is indexed a few seconds after the typing stops, so the question is asked until the answer cites Eldermarch.
  async function askUntilCited(app: AppSession, question: string) {
    // Finished turns only: a pending one shows no citation yet.
    const turns = app.page.locator(".lore-assistant .assistant-turn:not([aria-busy])");
    let asked = await turns.count();
    await expect(async () => {
      await ask(app, question);
      asked += 1;
      await expect(turns).toHaveCount(asked);
      await expect(turns.last().locator(".citation", { hasText: "Eldermarch" }).first()).toBeVisible({ timeout: 2_000 });
    }).toPass({ timeout: 30_000 });
  }

  test("a question about a secret is answered from it, with no switch to turn on", async ({ app }) => {
    const page = app.page;
    const panel = page.locator(".lore-assistant");
    await expect(panel.getByRole("textbox", { name: "Ask about your World" })).toBeVisible();
    await expect(panel.getByRole("checkbox")).toHaveCount(0);
    await ask(app, "What do dragons eat?");
    await expect(panel.locator(".assistant-turn:not([aria-busy]) .assistant-answer")).toHaveText("I don't have that in your world.");

    await selectNode(page, "Eldermarch");
    const secrets = page.locator("details.card-secrets");
    await secrets.locator("summary").click();
    await secrets.getByRole("button", { name: "Add Secret", exact: true }).click();
    await secrets.getByRole("textbox", { name: "Secret 1", exact: true }).fill("Dragons eat salt.");
    await expect(page.getByText("Saved.")).toBeVisible();

    await askUntilCited(app, "What do dragons eat?");
    // Nothing in the panel remarks on secrets, in the answers or in the chat history.
    await expect(panel.getByRole("list", { name: "Chat history" }).getByRole("listitem")).toHaveCount(1);
    await expect(panel).not.toContainText(/secret/i);
  });

  test("a Node that nobody knows is found and cited like any other", async ({ app }) => {
    await selectNode(app.page, "Eldermarch");
    await makeUnknown(app.page);
    await askUntilCited(app, "Who rules Eldermarch?");
  });
});

test.describe("who knows a fact", () => {
  // Node 9 is the Wandering Shrine, which shares no word with the question and has no Edge to Eldermarch. A number becomes
  // a citation only when the model was given a Node by that number, so the same reply shows whether it was named.
  test.use({ fakeAi: { ...AI_ON, replies: { "assistant.answer": "Only [9] knows it, and hides it." } } });

  test("the model is told who knows a Node, and its answer can cite them", async ({ app }) => {
    const page = app.page;
    await openAssistant(app);
    await indexReady(app);
    const answers = page.locator(".lore-assistant .assistant-turn:not([aria-busy]) .assistant-answer");
    await ask(app, "Who rules Eldermarch?");
    await expect(answers).toHaveText(["Only [9] knows it, and hides it."]);

    await selectNode(page, "Eldermarch");
    const known = nodeKnownBy(page);
    await known.scope("Only these").click();
    await known.knower("Wandering Shrine").click();
    await expect(known.summary).toHaveText("Known by Wandering Shrine.");
    await known.hiding.click();
    await expect(known.badge).toHaveText("Secret");

    await ask(app, "Who rules Eldermarch?");
    await expect(answers).toHaveText(["Only [9] knows it, and hides it.", "Only Wandering Shrine knows it, and hides it."]);
    await answers.last().getByRole("button", { name: "Wandering Shrine", exact: true }).click();
    await expect(page.locator("#index-card .card-title")).toHaveValue("Wandering Shrine");
  });
});

test.describe("saved conversations", () => {
  test.use({ fakeAi: AI_ON });

  test.beforeEach(async ({ app }) => {
    await openAssistant(app);
    await indexReady(app);
  });

  const saved = (app: AppSession) => app.page.getByRole("list", { name: "Chat history" });

  async function reopenAfterReload(app: AppSession) {
    await app.page.reload();
    await openSeededWorld(app);
    await app.page.getByRole("button", { name: "Lore Assistant" }).click();
  }

  test("a conversation is saved, reopens after a reload, and is deleted for good", async ({ app }) => {
    await ask(app, "Who rules Eldermarch?");
    await expect(saved(app).getByRole("listitem")).toHaveCount(1);
    await expect(saved(app).getByRole("listitem")).toContainText("Who rules Eldermarch?");
    await expect(saved(app).getByRole("listitem")).toContainText("1 question");
    await ask(app, "What about Quillwick?");
    await expect(saved(app).getByRole("listitem")).toContainText("2 questions");
    await expect(saved(app).getByRole("listitem")).toHaveCount(1);
    await app.page.getByRole("button", { name: "New Conversation" }).click();
    await expect(app.page.getByRole("list", { name: "Conversation", exact: true })).toHaveCount(0);

    await reopenAfterReload(app);
    await saved(app).getByRole("button", { name: "Who rules Eldermarch?", exact: true }).click();
    const turns = app.page.getByRole("list", { name: "Conversation", exact: true }).getByRole("listitem");
    await expect(turns).toHaveCount(2);
    await expect(turns.first().locator(".assistant-answer")).toHaveText("The ruler is named in Eldermarch.");
    await expect(turns.last().locator(".assistant-question")).toHaveText("What about Quillwick?");

    expect(readFileSync(app.worldPath).includes("Quillwick"), "the saved conversation is in the World file").toBe(true);
    await saved(app).getByRole("button", { name: "Delete Who rules Eldermarch?" }).click();
    await saved(app).getByRole("group", { name: "Confirm delete" }).getByRole("button", { name: "Delete for good" }).click();
    await expect(saved(app)).toHaveCount(0);
    await expect(app.page.getByRole("list", { name: "Conversation", exact: true })).toHaveCount(0);
    // Deleted for real: the text is gone from the World file's bytes, and the log never held it.
    expect(readFileSync(app.worldPath).includes("Quillwick")).toBe(false);
    expect(readFileSync(path.join(app.dataDir, "logs", "app.jsonl"), "utf8")).not.toContain("Quillwick");

    await reopenAfterReload(app);
    await expect(app.page.locator(".lore-assistant").getByRole("textbox", { name: "Ask about your World" })).toBeVisible();
    await expect(saved(app)).toHaveCount(0);
  });

  // A Checkpoint that holds one chat with one question, then that chat continued and a second chat started.
  async function chatsChangedSinceACheckpoint(app: AppSession) {
    const page = app.page;
    await ask(app, "Who rules Eldermarch?");
    await expect(saved(app).getByRole("listitem")).toContainText("1 question");
    // A lore change, so reopening the World takes a Checkpoint, which holds the chat as it is now.
    await selectNode(page, "King Aldric");
    await page.locator('section[aria-label="Edges"] li', { hasText: "funds" }).getByLabel(/^Time State for edge/).selectOption("past");
    await expect(page.getByRole("button", { name: /^Undo/ })).toBeEnabled();
    await reopenAfterReload(app);
    await indexReady(app);
    await saved(app).getByRole("button", { name: "Who rules Eldermarch?", exact: true }).click();
    await ask(app, "What about Quillwick?");
    await expect(saved(app).getByRole("listitem")).toContainText("2 questions");
    await page.getByRole("button", { name: "New Conversation" }).click();
    await ask(app, "Who rules Eldermarch?");
    await expect(saved(app).getByRole("listitem")).toHaveCount(2);
  }

  // Restores the newest Checkpoint with the given chats choice, or the default when none is given.
  async function restoreNewest(app: AppSession, chats?: RegExp) {
    const page = app.page;
    await page.getByRole("button", { name: "Restore an earlier version…" }).click();
    const dialog = page.getByRole("dialog", { name: "Restore an earlier version" });
    await dialog.getByRole("button", { name: /\d+ changes?$/ }).first().click();
    const group = dialog.getByRole("group", { name: "Lore Assistant chats" });
    await expect(group.getByRole("radio", { name: /^Keep my current chats/ })).toBeChecked();
    await expect(group).toContainText("Chats you deleted do not come back");
    if (chats) await group.getByRole("radio", { name: chats }).check();
    await dialog.getByRole("button", { name: "Restore", exact: true }).click();
    await expect(page.getByRole("status").filter({ hasText: /^Restored the version from / })).toBeVisible();
    await page.getByRole("button", { name: "Lore Assistant" }).click();
  }

  test("restoring an earlier version keeps the current chats by default", async ({ app }) => {
    await chatsChangedSinceACheckpoint(app);
    await restoreNewest(app);
    await expect(saved(app).getByRole("listitem")).toHaveCount(2);
    await expect(saved(app).getByRole("listitem").filter({ hasText: "2 questions" })).toHaveCount(1);
  });

  test("restoring an earlier version can restore the chats as they were in that version", async ({ app }) => {
    await chatsChangedSinceACheckpoint(app);
    await restoreNewest(app, /^Restore the chats as they were in that version/);
    await expect(saved(app).getByRole("listitem")).toHaveCount(1);
    await expect(saved(app).getByRole("listitem")).toContainText("1 question");
    expect(readFileSync(app.worldPath).includes("Quillwick"), "the later question is gone from the World file").toBe(false);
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
    await expect(panel.getByRole("checkbox")).toHaveCount(0);

    await ask(app, "salt roads");
    await expect(panel.locator(".lore-fallback")).toHaveText(
      "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.",
    );
    await panel.getByRole("list", { name: "Keyword matches" }).getByRole("button", { name: "Khazan", exact: true }).click();
    await expect(app.page.locator("#index-card .card-title")).toHaveValue("Khazan");
  });

  test("keyword matches include a Node that nobody knows", async ({ app }) => {
    await openAssistant(app);
    await selectNode(app.page, "Khazan");
    await makeUnknown(app.page);
    await ask(app, "salt roads");
    await expect(
      app.page.locator(".lore-assistant").getByRole("list", { name: "Keyword matches" }).getByRole("button", { name: "Khazan", exact: true }),
    ).toBeVisible();
  });
});
