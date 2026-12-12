import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { closeSettings, openSettings } from "./helpers";
import { REPO } from "./paths";

// The stage lists are drafts the DM corrects in the data file, so these tests read it rather than name stages.
interface DataMode {
  id: string;
  name: string;
  stages: { id: string; name: string; opener: string }[];
}
const MODES: DataMode[] = JSON.parse(readFileSync(path.join(REPO, "data", "onboarding", "modes.json"), "utf8")).modes;
function dataMode(id: string): DataMode {
  const mode = MODES.find((m) => m.id === id);
  if (!mode) throw new Error(`No ${id} mode in data/onboarding/modes.json`);
  return mode;
}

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

/** Every file under a folder whose bytes contain the text. */
function filesHolding(dir: string, text: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const file = path.join(dir, name);
    if (statSync(file).isDirectory()) return filesHolding(file, text);
    return readFileSync(file).includes(Buffer.from(text, "utf8")) ? [file] : [];
  });
}

const SUMMARY = "Harasia is a port city of glass towers, ruled by Lady Veyl.";

function nodeItem(app: AppSession, title: string) {
  return app.page.locator("[data-node-item]").getByRole("button", { name: title, exact: true });
}

test.describe("onboarding with AI", () => {
  test.use({
    fakeAi: { devices: [RTX], replies: { "onboarding.turn": TURN, "onboarding.redo": REDO, "onboarding.summary": SUMMARY } },
  });

  test("a new World offers Conversational onboarding; proposals are accepted, edited or sent back, and accepts undo", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createWorld(app, "Brightmoor");
    const panel = page.getByRole("region", { name: "Onboarding", exact: true });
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

    // Finishing: the model drafts a summary of the Nodes onboarding created (the undone accept is not one).
    await panel.getByRole("button", { name: "Finish onboarding" }).click();
    const summary = panel.getByRole("textbox", { name: "Summary" });
    await expect(summary).toHaveValue(SUMMARY);
    await expect(panel.getByLabel("Nodes created")).toHaveText("Nodes created: Harasia, Lady Veyl");
    await summary.fill(`${SUMMARY} Edited by the DM.`);
    await panel.getByRole("button", { name: "Save summary" }).click();
    await expect(panel).toHaveCount(0);

    // The summary is kept in the World; the chat is not. The list lives in the settings dialog.
    await openSettings(page);
    const saved = page.getByRole("region", { name: "Onboarding summaries" });
    await saved.getByRole("button", { name: "Conversational onboarding", exact: true }).click();
    await expect(saved.getByLabel("Onboarding summary")).toContainText(`${SUMMARY} Edited by the DM.`);
    await expect(saved.getByLabel("Onboarding summary")).toContainText("Nodes created: Harasia, Lady Veyl");
    expect(filesHolding(app.dataDir, "ruled by Lord Veyl")).toEqual([]);
    expect(filesHolding(app.dataDir, "Edited by the DM.").length).toBeGreaterThan(0);

    // Deleting is final, after a confirm, and scrubs the summary from the World file.
    await saved.getByRole("button", { name: "Delete Conversational onboarding" }).click();
    await saved.getByRole("button", { name: "Delete for good" }).click();
    await expect(saved).toContainText("No onboarding summaries saved.");
    await closeSettings(page);
    expect(filesHolding(app.dataDir, "Edited by the DM.")).toEqual([]);
  });
});

const STAGED_TURN = JSON.stringify({
  reply: "What else belongs in this stage?",
  proposals: [{ title: "Harasia", label: "City", hook: "A port city of glass towers.", traits: [], links: [] }],
});

test.describe("staged onboarding modes", () => {
  test.use({ fakeAi: { devices: [RTX], replies: { "onboarding.turn": STAGED_TURN } } });

  for (const id of ["top-down", "bottom-up"]) {
    test(`${id} walks every stage of its list in order, and only the app moves it on`, { annotation: SOURCE }, async ({ app }) => {
      const mode = dataMode(id);
      const { page } = app;
      await createWorld(app, `World ${id}`);
      const panel = page.getByRole("region", { name: "Onboarding", exact: true });
      await panel.getByRole("button", { name: mode.name, exact: true }).click();
      const conversation = panel.getByLabel("Onboarding conversation");
      const stages = panel.getByRole("list", { name: "All stages" });
      await expect(stages.getByRole("listitem")).toHaveText(mode.stages.map((s) => s.name));

      for (const [i, stage] of mode.stages.entries()) {
        await expect(panel.getByLabel("Onboarding stage")).toHaveText(`Stage ${i + 1} of ${mode.stages.length}: ${stage.name}`);
        await expect(stages.locator("[aria-current=step]")).toHaveText(stage.name);
        await expect(conversation.locator(":scope > li").last()).toHaveText(stage.opener);

        await panel.getByRole("textbox", { name: "Your message" }).fill(`Ideas for ${stage.name}.`);
        await panel.getByRole("button", { name: "Send", exact: true }).click();
        await expect(conversation.locator(":scope > li").last()).toHaveText("What else belongs in this stage?");
        // The model's reply does not move the stage on.
        await expect(panel.getByLabel("Onboarding stage")).toHaveText(`Stage ${i + 1} of ${mode.stages.length}: ${stage.name}`);
        if (i === 0) {
          const harasia = panel.getByRole("list", { name: "Proposals" }).getByRole("listitem", { name: "Proposal Harasia" });
          await harasia.getByRole("button", { name: "Accept" }).click();
          await expect(harasia).toContainText("Accepted.");
          await expect(nodeItem(app, "Harasia")).toBeVisible();
        }
        if (i < mode.stages.length - 1) await panel.getByRole("button", { name: "Next stage" }).click();
      }

      await expect(panel.getByRole("button", { name: "Next stage" })).toHaveCount(0);
      await expect(conversation.locator(":scope > li")).toHaveCount(mode.stages.length * 3);
      await panel.getByRole("button", { name: "Finish onboarding" }).click();
      // The model's draft summary can be discarded: nothing is saved.
      await expect(panel.getByRole("textbox", { name: "Summary" })).not.toHaveValue("");
      await panel.getByRole("button", { name: "Discard" }).click();
      await expect(panel).toHaveCount(0);
      await openSettings(page);
      await expect(page.getByRole("region", { name: "Onboarding summaries" })).toContainText("No onboarding summaries saved.");
      await closeSettings(page);
      await expect(nodeItem(app, "Harasia")).toBeVisible();
    });
  }
});

test.describe("onboarding without a usable GPU", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("a new World is blank with a checklist of stage names and the banner; opening a World offers no onboarding", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createWorld(app, "Quietvale");
    await expect(page.getByRole("alert", { name: "AI unavailable" })).toBeVisible();
    const panel = page.getByRole("region", { name: "Onboarding", exact: true });
    const list = panel.getByLabel("Onboarding checklist");
    await expect(list.getByRole("group", { name: "Conversational" })).toBeVisible();
    await expect(list.getByRole("checkbox", { name: "Open conversation" })).toBeVisible();
    for (const mode of MODES) {
      const group = list.getByRole("group", { name: mode.name });
      await expect(group.getByRole("checkbox")).toHaveCount(mode.stages.length);
      for (const stage of mode.stages) await expect(group.getByRole("checkbox", { name: stage.name })).toBeVisible();
    }
    await expect(panel.getByRole("button", { name: "Conversational", exact: true })).toHaveCount(0);
    await expect(page.locator("[data-node-item]")).toHaveCount(0);
    await panel.getByRole("button", { name: "Done" }).click();

    // Without AI the DM may write the summary by hand (or skip it).
    await expect(panel.getByLabel("Nodes created")).toHaveText("No Nodes were created.");
    await expect(panel.getByRole("button", { name: "Save summary" })).toBeDisabled();
    await panel.getByRole("textbox", { name: "Summary" }).fill("A quiet valley; nothing settled yet.");
    await panel.getByRole("button", { name: "Save summary" }).click();
    await expect(panel).toHaveCount(0);
    await openSettings(page);
    const saved = page.getByRole("region", { name: "Onboarding summaries" });
    await saved.getByRole("button", { name: "Onboarding", exact: true }).click();
    await expect(saved.getByLabel("Onboarding summary")).toContainText("A quiet valley; nothing settled yet.");
    await closeSettings(page);

    // Onboarding is offered only at creation.
    await page.getByRole("button", { name: "Close World" }).click();
    await openSeededWorld(app);
    await expect(page.getByRole("region", { name: "Onboarding", exact: true })).toHaveCount(0);
  });
});
