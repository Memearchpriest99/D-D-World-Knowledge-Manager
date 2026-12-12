import { test, expect, openSeededWorld } from "./harness";
import { selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/tokens.css, src/fonts.css, src/scrollFrame.css" };

test.describe("dark only", () => {
  test("the World screen is dark whatever colour scheme the system asks for", { annotation: SOURCE }, async ({ app }, testInfo) => {
    const page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "King Aldric");
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      await expect(page.locator(".graph-section")).toBeVisible();
      const surface = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--surface").trim());
      expect(surface).toBe("#05070d");
      const shot = await page.screenshot({ fullPage: true });
      await testInfo.attach(`system-${scheme}.png`, { body: shot, contentType: "image/png" });
    }
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe("dark");
  });

  test("the display and body fonts load from the app itself", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const fontRequests: string[] = [];
    page.on("request", (req) => {
      if (req.resourceType() === "font") fontRequests.push(req.url());
    });
    await openSeededWorld(app);
    await page.evaluate(() => document.fonts.ready);
    const loaded = await page.evaluate(() =>
      [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family.replace(/"/g, "")),
    );
    expect(loaded).toEqual(expect.arrayContaining(["Nodesto Caps Condensed", "Alegreya"]));
    const origin = new URL(page.url()).origin;
    for (const url of fontRequests) expect(new URL(url).origin, url).toBe(origin);
  });
});
