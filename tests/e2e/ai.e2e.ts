import { readFileSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { openSettings } from "./helpers";

const INTEL = { name: "Intel(R) Arc(TM) 140T GPU", totalMib: 8988, freeMib: 8283, integrated: true };
const RTX = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };

async function openAiPanel(app: AppSession) {
  // The AI section lives in the settings dialog, opened from its gear.
  if (!(await app.page.getByRole("dialog", { name: "Settings" }).isVisible())) await openSettings(app.page);
  const summary = app.page.locator("summary", { hasText: "AI and GPU" });
  const details = app.page.locator("details#ai-settings");
  if ((await details.getAttribute("open")) === null) await summary.click();
  await expect(app.page.getByRole("group", { name: "GPU for AI" })).toBeVisible();
}

function radioFor(app: AppSession, name: string) {
  return app.page.getByRole("radio", { name: new RegExp(`^${name.replace(/[()]/g, "\\$&")}:`) });
}

test.describe("with an integrated and a discrete GPU", () => {
  test.use({ fakeAi: { devices: [INTEL, RTX] } });

  test("the picker lists both GPUs, preselects the discrete one and remembers a new choice", async ({ app }) => {
    await openSeededWorld(app);
    await openAiPanel(app);
    await expect(radioFor(app, RTX.name)).toBeChecked();
    await expect(radioFor(app, INTEL.name)).not.toBeChecked();
    const intelRow = app.page.locator(".ai-device", { hasText: INTEL.name });
    await expect(intelRow).toContainText("Integrated, shares system memory");
    await expect(app.page.locator(".ai-device", { hasText: RTX.name })).toContainText("7.7 GB, 7.0 GB free");
    await expect(app.page.locator("#ai-settings").getByRole("status").first()).toContainText(
      `AI is on: Large model on ${RTX.name}.`,
    );
    // The fake build lists Vulkan only, so Vulkan is the backend in use and the panel says why (ticket 08).
    await expect(app.page.locator(".ai-backends")).toContainText(`GPU: ${RTX.name}`);
    await expect(app.page.locator(".ai-backends")).toContainText("Vulkan: in use.");
    // Only one backend is listed, so there is nothing to benchmark and no benchmark row (ticket 11).
    await expect(app.page.locator(".ai-backends")).not.toContainText("Benchmark");

    // The radio follows the supervisor: it shows checked once the GPU has loaded.
    await radioFor(app, INTEL.name).click();
    await expect(radioFor(app, INTEL.name)).toBeChecked();
    await expect(app.page.locator("#ai-settings").getByRole("status").first()).toContainText(INTEL.name);
    const saved = JSON.parse(readFileSync(path.join(app.dataDir, "ai-settings.json"), "utf8"));
    expect(saved.device).toContain(INTEL.name);
  });

  test("the GPU the DM chose is still chosen after the app is relaunched", async ({ app }) => {
    await openSeededWorld(app);
    await openAiPanel(app);
    await radioFor(app, INTEL.name).click();
    await expect(radioFor(app, INTEL.name)).toBeChecked();

    // Without the saved choice the discrete GPU would be preselected again, so this shows the file was read back.
    await app.relaunch();
    await openSeededWorld(app);
    await openAiPanel(app);
    await expect(radioFor(app, INTEL.name)).toBeChecked();
    await expect(radioFor(app, RTX.name)).not.toBeChecked();
  });
});

test.describe("on a GPU that only fits the small model", () => {
  test.use({ fakeAi: { devices: [{ ...RTX, freeMib: 5000 }] } });

  test("the DM is told a smaller model was forced, naming the GPU and its memory", async ({ app }) => {
    await openSeededWorld(app);
    await openAiPanel(app);
    await expect(app.page.locator(".ai-notice")).toHaveText(`Using Small model: ${RTX.name} has 4.9 GB available.`);
    await expect(app.page.getByRole("alert", { name: "AI unavailable" })).toHaveCount(0);
  });
});

test.describe("on a GPU that fits no model", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("a persistent banner names the reason and opens the GPU picker", async ({ app }) => {
    const startBanner = app.page.getByRole("alert", { name: "AI unavailable" });
    await expect(startBanner).toContainText("AI is off. Intel(R) UHD Graphics has 1.8 GB available");
    await openSeededWorld(app);
    const banner = app.page.getByRole("alert", { name: "AI unavailable" });
    await expect(banner).toContainText("Everything else works without it.");
    await banner.getByRole("button", { name: "Choose GPU" }).click();
    await expect(app.page.getByRole("group", { name: "GPU for AI" })).toBeVisible();
    await expect(app.page.locator(".ai-device")).toContainText("Too little free memory for any model");
    // Checking again does not make room: the banner stays.
    await app.page.getByRole("button", { name: "Check Again" }).click();
    await expect(banner).toBeVisible();
  });
});

test.describe("on a GPU whose loads crash", () => {
  test.use({ fakeAi: { devices: [RTX], loadCrashes: 2 } });

  test("two crashes mark the GPU failed until Retry", async ({ app }) => {
    await openSeededWorld(app);
    const banner = app.page.getByRole("alert", { name: "AI unavailable" });
    await expect(banner).toContainText("stopped while loading");
    await openAiPanel(app);
    await app.page.getByRole("button", { name: "Check Again" }).click();
    await expect(banner).toContainText("crashed twice while loading");
    const row = app.page.locator(".ai-device", { hasText: RTX.name });
    await expect(row).toContainText("Crashed while loading");
    await row.getByRole("button", { name: "Retry" }).click();
    await expect(banner).toHaveCount(0);
    await expect(app.page.locator("#ai-settings").getByRole("status").first()).toContainText("AI is on");
  });
});

test.describe("with a slow model", () => {
  test.use({
    fakeAi: {
      devices: [RTX],
      reply: "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen",
      replyDelayMs: 200,
    },
  });

  test("a reply streams in and Cancel stops it", async ({ app }) => {
    await openSeededWorld(app);
    await openAiPanel(app);
    await app.page.getByRole("textbox", { name: "Prompt" }).fill("Count for me.");
    await app.page.getByRole("button", { name: "Send" }).click();
    const reply = app.page.getByLabel("Model reply");
    await expect(reply).toContainText("one two");
    await app.page.getByRole("button", { name: "Cancel" }).click();
    await expect(app.page.locator(".ai-try").getByRole("status")).toHaveText("Cancelled.");
    await expect(reply).not.toContainText("fifteen");
  });
});
