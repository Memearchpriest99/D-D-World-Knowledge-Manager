import { existsSync, readdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test, expect, openSeededWorld } from "./harness";
import { closeSettings, openSettings, readCanvas, selectNode } from "./helpers";
import { CURRENT_SCHEMA_VERSION } from "./lib/schemaVersion";
import type { Page } from "@playwright/test";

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

  test("a frozen World from an older schema upgrades, the DM is told, and a .pre- backup is left beside it", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const backup = `${app.worldPath}.pre-v7.bak`;
    expect(schemaVersion(app.worldPath)).toBe("6"); // schema-guard: frozen (the version the seed tool wrote)
    expect(existsSync(backup)).toBe(false);

    await openSeededWorld(app);

    // The upgrade note is a dismissible banner, not a status message: nothing announces it.
    const banner = page.getByRole("region", { name: "Upgrade notes" });
    await expect(banner).toContainText(`Saved a copy of the World before upgrading it to schema ${CURRENT_SCHEMA_VERSION}`);
    await expect(banner).toContainText("frozen.world.pre-v7.bak");
    await expect(page.getByRole("status").filter({ hasText: "Saved a copy of the World" })).toHaveCount(0);
    expect(existsSync(backup)).toBe(true);
    expect(schemaVersion(app.worldPath)).toBe(String(CURRENT_SCHEMA_VERSION));
    await expect(page.locator(".world")).toBeVisible();

    // Dismissing the banner removes it for this open World.
    await banner.getByRole("button", { name: "Dismiss upgrade notes" }).click();
    await expect(banner).toBeHidden();
    await expect(page.locator(".world")).toBeVisible();
  });
});

const NOBODY = "Known by nobody in the World. Only you know this.";

/** The schema version of every Checkpoint in the data folder. */
function checkpointVersions(dataDir: string): string[] {
  const dir = path.join(dataDir, "checkpoints");
  if (!existsSync(dir)) return [];
  const files = readdirSync(dir, { recursive: true }).map(String).filter((name) => name.endsWith(".world"));
  return files.map((name) => schemaVersion(path.join(dir, name)));
}

/** The labels of the Edges on the canvas, each on one line, in alphabetical order. */
async function edgeLabels(page: Page): Promise<string[]> {
  const edges = (await readCanvas(page, "graph"))?.edges ?? [];
  return edges.map((e) => e.label.replace(/\s+/g, " ")).sort();
}

test.describe("opening a World from before secrets had knowers (ADR 0034)", () => {
  test.use({ scenario: "frozen-secrets" });

  test("the secrets text, the DM's own Secret Label and the links from a secret upgrade, and the DM is told once", { annotation: SOURCE }, async ({ app }) => {
    let page = app.page;
    const old = "16"; // schema-guard: frozen (the version the seed tool wrote)
    expect(schemaVersion(app.worldPath)).toBe(old);
    expect(checkpointVersions(app.dataDir)).toEqual([]);

    await openSeededWorld(app);

    // Two notes only: the secret made from the old text and the link the DM renamed have none.
    const banner = page.getByRole("region", { name: "Upgrade notes" });
    await expect(banner.getByRole("listitem")).toHaveText([
      "1 Node with your own Secret Label is now secret. Nobody is recorded as knowing it, so View as hides it until you fill in its Known by list.",
      "1 link had its own Known by list. It comes from a secret, so it now follows the secret's list.",
    ]);
    expect(schemaVersion(app.worldPath)).toBe(String(CURRENT_SCHEMA_VERSION));

    // The Checkpoint holds the World as it was, and the DM can restore it.
    expect(checkpointVersions(app.dataDir)).toEqual([old]);
    await page.getByRole("button", { name: "Restore an earlier version…" }).click();
    const restore = page.getByRole("dialog", { name: "Restore an earlier version" });
    await expect(restore.getByRole("button", { name: /\d+ changes?$/ })).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(restore).toHaveCount(0);

    // The old text is one secret, as written, known by nobody.
    await selectNode(page, "Duke Perrin");
    const secrets = page.locator("details.card-secrets");
    await secrets.locator("summary").click();
    await expect(secrets.getByRole("textbox", { name: /^Secret \d+$/ })).toHaveCount(1);
    await expect(secrets.getByRole("textbox", { name: "Secret 1", exact: true })).toHaveValue(
      /^He pays the @\[Boar Guard\]\(node:\d+\) and owns the @\[Old Mill\]\(node:\d+\)\.$/,
    );
    await expect(secrets.locator("p.known-by-summary")).toHaveText(NOBODY);

    // The mention link is secret and has lost its own list (Lady Ysra). The renamed one is still public.
    const link = page.locator("#index-card .edge-row", { hasText: "is mentioned" });
    await expect(link.locator(".audience-badge")).toHaveText("[Known by its secret]");
    await expect(link).toContainText(NOBODY);
    const renamed = page.locator("#index-card .edge-row", { hasText: "secretly owns" });
    await expect(renamed.locator(".audience-badge")).toHaveCount(0);
    await expect(renamed.locator("p.known-by-summary")).toContainText("Known to everyone.");
    await expect.poll(() => edgeLabels(page)).toEqual(["is mentioned (unknown)", "secretly owns"]);

    // The link follows its secret's list from now on, and the renamed one does not.
    await secrets.getByRole("radio", { name: "Only these, secret 1", exact: true }).click();
    await secrets.getByRole("checkbox", { name: "Silas Quint knows secret 1", exact: true }).click();
    await expect(link).toContainText("Known by Silas Quint.");
    await expect(renamed.locator("p.known-by-summary")).toContainText("Known to everyone.");

    // The DM's own Label is the built-in one now, on the same Node and in the same Tier.
    await selectNode(page, "The Drowned Hand");
    await expect(page.locator("#index-card .chip-secret-node")).toHaveText("Secret");
    await expect(page.getByRole("list", { name: "Labels on this Node" }).locator(".label-chip > span")).toHaveText(["Secret"]);
    const known = page.getByRole("region", { name: "Who knows this Node", exact: true });
    await expect(known.locator("p.known-by-summary")).toHaveText(NOBODY);
    await openSettings(page);
    const tier = page.getByRole("dialog", { name: "Settings" }).getByLabel("Tier for Secret", { exact: true });
    await expect(tier.locator("option:checked")).toHaveText("City");
    await closeSettings(page);

    // The banner was not dismissed, and a restart upgrades nothing, so it does not come back.
    await expect(banner).toBeVisible();
    await app.relaunch();
    page = app.page;
    await openSeededWorld(app);
    await selectNode(page, "Duke Perrin");
    await expect(page.locator("#index-card .edge-row", { hasText: "is mentioned" })).toContainText("Known by Silas Quint.");
    await expect(page.getByRole("region", { name: "Upgrade notes" })).toHaveCount(0);
  });
});
