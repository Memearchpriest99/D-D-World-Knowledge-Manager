import { test, expect, openSeededWorld } from "./harness";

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
    // The e2e build has no download address, so it says where the files go instead of offering a download.
    await expect(offer).toContainText("Downloads are not set up in this build");
    await expect(offer.getByRole("button", { name: "Download" })).toHaveCount(0);
  });
});
