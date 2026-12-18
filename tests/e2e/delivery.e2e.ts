import { test, expect, openSeededWorld, modelDownloadRequests } from "./harness";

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
