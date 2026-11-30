import { test, expect, openSeededWorld } from "./harness";

test("the real app opens the seeded World and exposes the e2e probe", async ({ app }) => {
  await openSeededWorld(app);
  await expect(app.page.getByRole("heading", { name: "Eldermarch", level: 1 })).toBeVisible();
  const probe = await app.page.evaluate(() => typeof window.__e2e);
  expect(probe).toBe("object");
});
