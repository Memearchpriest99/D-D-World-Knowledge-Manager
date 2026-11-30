import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/theme.ts" };

test.describe("light and dark schemes", () => {
  for (const scheme of ["light", "dark"] as const) {
    test(`the World screen renders in the ${scheme} scheme`, { annotation: SOURCE }, async ({ app }, testInfo) => {
      const page = app.page;
      await openSeededWorld(app);
      await selectNode(page, "King Aldric");
      await page.emulateMedia({ colorScheme: scheme });
      await expect(page.locator(".graph-section")).toBeVisible();
      const shot = await page.screenshot({ fullPage: true });
      await testInfo.attach(`${scheme}.png`, { body: shot, contentType: "image/png" });
      const matches = await page.evaluate(() => window.matchMedia("(prefers-color-scheme: dark)").matches);
      expect(matches).toBe(scheme === "dark");
    });
  }
});
