import { existsSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { test, expect, openSeededWorld } from "./harness";

const SOURCE = { type: "source", description: "src/App.tsx" };

/** The schema version recorded in a World file, read without changing it. */
function schemaVersion(file: string): string {
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    return (db.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as { value: string }).value;
  } finally {
    db.close();
  }
}

test.describe("opening an older World", () => {
  test.use({ scenario: "frozen" });

  test("a frozen schema 6 World upgrades, the DM is told, and a .pre- backup is left beside it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const backup = `${app.worldPath}.pre-v7.bak`;
    expect(schemaVersion(app.worldPath)).toBe("6");
    expect(existsSync(backup)).toBe(false);

    await openSeededWorld(app);

    // The upgrade note is a dismissible banner, not a status message: nothing announces it.
    const banner = page.getByRole("region", { name: "Upgrade notes" });
    await expect(banner).toContainText("Saved a copy of the World before upgrading it to schema 16");
    await expect(banner).toContainText("frozen.world.pre-v7.bak");
    await expect(page.getByRole("status").filter({ hasText: "Saved a copy of the World" })).toHaveCount(0);
    expect(existsSync(backup)).toBe(true);
    expect(schemaVersion(app.worldPath)).toBe("16");
    await expect(page.locator(".world")).toBeVisible();

    // Dismissing the banner removes it for this open World.
    await banner.getByRole("button", { name: "Dismiss upgrade notes" }).click();
    await expect(banner).toBeHidden();
    await expect(page.locator(".world")).toBeVisible();
  });
});
