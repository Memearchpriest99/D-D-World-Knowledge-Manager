import { test, expect, openSeededWorld } from "./harness";

const RTX = { name: "NVIDIA GeForce RTX 5060 Laptop GPU", totalMib: 7899, freeMib: 7131 };

test.describe("with AI on and a World that has no vectors yet", () => {
  // Each embedding takes a moment, so the backfill of the seeded World (no vectors yet) can be watched.
  test.use({ fakeAi: { devices: [RTX], embedDelayMs: 150 } });

  test("opening the World backfills the search index with visible progress, then search is by meaning", async ({ app }) => {
    await openSeededWorld(app);
    // The index line shows in meaning mode (ticket 03).
    await app.page.getByRole("radio", { name: "By meaning" }).check();
    const index = app.page.getByRole("status", { name: "Search index" });
    await expect(index).toContainText(/Indexing lore for search: \d+ of \d+ Nodes/);
    await expect(app.page.getByLabel("Indexing progress")).toBeVisible();
    await expect(index).toHaveText(/Search by meaning is ready: \d+ Nodes indexed\./, { timeout: 30_000 });
    await expect(app.page.getByLabel("Indexing progress")).toHaveCount(0);

    await app.page.getByRole("searchbox", { name: "Search Nodes" }).fill("Who rules Eldermarch?");
    await app.page.getByRole("searchbox", { name: "Search Nodes" }).press("Enter");
    const results = app.page.getByRole("list", { name: "Search results" });
    await expect(results.getByRole("listitem").first()).toContainText("% match");
    await expect(app.page.locator(".lore-fallback")).toHaveCount(0);

    // Include DM Secrets searches the full index, and the results say so.
    await app.page.getByRole("checkbox", { name: "Include DM Secrets" }).check();
    await app.page.getByRole("searchbox", { name: "Search Nodes" }).press("Enter");
    await expect(app.page.getByRole("status").filter({ hasText: "These results searched DM Secrets too." })).toBeVisible();
  });
});

test.describe("with AI unavailable", () => {
  test.use({ fakeAi: { devices: [{ name: "Intel(R) UHD Graphics", totalMib: 4096, freeMib: 1800, integrated: true }] } });

  test("lore search falls back to keywords in titles and hooks and says so", async ({ app }) => {
    await openSeededWorld(app);
    await app.page.getByRole("radio", { name: "By meaning" }).check();
    await expect(app.page.getByRole("status", { name: "Search index" })).toHaveText(
      "Search by meaning is off while AI is off. Searches use keywords in titles and hooks.",
    );

    await app.page.getByRole("searchbox", { name: "Search Nodes" }).fill("salt roads");
    await app.page.getByRole("searchbox", { name: "Search Nodes" }).press("Enter");

    await expect(app.page.locator(".lore-fallback")).toHaveText(
      "AI is off, so these are keyword matches in titles and hooks, not a search by meaning.",
    );
    const results = app.page.getByRole("list", { name: "Search results" });
    await expect(results.getByRole("button", { name: "Khazan", exact: true })).toBeVisible();
  });
});
