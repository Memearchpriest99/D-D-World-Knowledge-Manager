import { test, expect, openSeededWorld, modelDownloadRequests, type AppSession } from "./harness";
import { openSettings } from "./helpers";

const RTX = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };

test.describe("when the model files are missing", () => {
  // Both tiers' loads report a missing file, as on a fresh install.
  test.use({ fakeAi: { devices: [RTX], missingLoads: 2 } });

  test("the banner offers the download and the AI panel names the tier and the GPU", async ({ app }) => {
    await openSeededWorld(app);
    const banner = app.page.getByRole("alert", { name: "AI unavailable" });
    await expect(banner).toContainText("is not installed");
    await banner.getByRole("button", { name: "Download model" }).click();

    const offer = app.page.getByRole("region", { name: "Model download" });
    await expect(offer).toContainText(`AI needs the Large model for ${RTX.name}`);
    await expect(offer).not.toContainText("Downloads are not set up in this build");
    // Each model in the download names its licence, and the texts are kept beside the files (ticket 17).
    await expect(offer.getByRole("list", { name: "Licences" })).toContainText("Apache-2.0");
    await expect(offer).toContainText("is saved in the AI folder beside its files");

    // The build carries the release address; the harness points it at a local server that answers 404, so
    // the download is offered and tried, and fails without reaching the real release.
    const before = modelDownloadRequests().length;
    await offer.getByRole("button", { name: "Download", exact: true }).click();
    await expect(offer.getByRole("alert")).toContainText("The download server answered 404", { timeout: 20_000 });
    const asked = modelDownloadRequests().slice(before);
    expect(asked.length).toBeGreaterThan(0);
    expect(asked.every((p) => p.startsWith("/e2e-models/"))).toBe(true);
    await expect(offer.getByRole("button", { name: /^(Continue download|Download)$/ })).toBeVisible();
  });
});

async function openAiPanel(app: AppSession) {
  // The AI section lives in the settings dialog, opened from its gear.
  if (!(await app.page.getByRole("dialog", { name: "Settings" }).isVisible())) await openSettings(app.page);
  const summary = app.page.locator("summary", { hasText: "AI and GPU" });
  const details = app.page.locator("details#ai-settings");
  if ((await details.getAttribute("open")) === null) await summary.click();
  await expect(app.page.getByRole("group", { name: "GPU for AI" })).toBeVisible();
}

test.describe("when AI is on and a download adds the second engine", () => {
  // The fake's CUDA backend is the one AI runs on. Its Vulkan engine is missing until a download writes it, so
  // the benchmark waits for it (ticket 11). The fake download writes placeholder files, so no release is fetched.
  test.use({ fakeAi: { devices: [RTX], secondBackend: "vulkan" } });

  test("the download starts the backend benchmark without Check Again or a restart", async ({ app }) => {
    await openSeededWorld(app);
    await openAiPanel(app);
    await expect(app.page.locator("#ai-settings").getByRole("status").first()).toContainText("AI is on");
    const rows = app.page.locator(".ai-backends");
    await expect(rows).toContainText("Benchmark waits for the Vulkan engine to download.");

    const offer = app.page.getByRole("region", { name: "Model download" });
    await expect(offer).toContainText("which times Vulkan on this GPU");
    const before = modelDownloadRequests().length;
    await offer.getByRole("button", { name: "Download", exact: true }).click();

    // The download rechecks AI and starts the benchmark by itself: its verdict replaces the waiting row.
    await expect(rows).not.toContainText("Benchmark waits", { timeout: 30_000 });
    // A timed verdict, or a run the machine's load stopped or skipped: both show the benchmark started (a busy machine
    // during the full suite can end it, ticket 11). This assertion stays loose on purpose. Which backend the verdict
    // picks is checked by the pure tests in crates/inference/tests/benchmark_verdict.rs, not here.
    await expect(rows).toContainText(/tokens a second|Benchmark (stopped|skipped): the machine/, { timeout: 30_000 });
    await expect(app.page.locator("#ai-settings").getByRole("status").first()).toContainText("AI is on");
    // The fake served the files, so the release server was never asked for one.
    expect(modelDownloadRequests().length).toBe(before);
  });
});
