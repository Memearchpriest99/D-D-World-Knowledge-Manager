import { existsSync, readdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test, expect, openSeededWorld } from "./harness";
import { closeSettings, nodeKnownBy, openSettings, readCanvas, selectNode } from "./helpers";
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

    // Each change once, and true together: the link is not counted again, and the link the DM renamed has no note.
    const banner = page.getByRole("region", { name: "Upgrade notes" });
    await expect(banner.getByRole("listitem")).toHaveText([
      "1 link had its own Known by list. It comes from a secret, so it now follows its secret's Known by.",
      "1 Node and 1 secret are now Unknown: nobody in the World knows them, so View as leaves them out.",
      "The Secret Label stays as an ordinary Label, because a Tier uses it. Who knows a Node is now set on its card, under Known by.",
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
    await expect(link.locator(".audience-badge")).toHaveText("[Unknown]");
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

    // The DM's own Label made its Node secret, so nobody knows it now. The Tier uses the Label, so it stays, as an ordinary
    // one on the same Node.
    await selectNode(page, "The Drowned Hand");
    await expect(nodeKnownBy(page).badge).toHaveText("Unknown");
    await expect(page.getByRole("list", { name: "Labels on this Node" }).locator(".label-chip > span")).toHaveText(["Secret"]);
    await expect(nodeKnownBy(page).summary).toHaveText(NOBODY);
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

test.describe("opening a World from before Known by had levels (ADR 0034, amendment of 2026-12-30)", () => {
  test.use({ scenario: "frozen-levels" });

  test("the DM reads what became Secret, Unknown and Little known, and finds it on the cards", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    const old = "18"; // schema-guard: frozen (the version the seed tool wrote)
    expect(schemaVersion(app.worldPath)).toBe(old);

    await openSeededWorld(app);

    await expect(page.getByRole("region", { name: "Upgrade notes" }).getByRole("listitem")).toHaveText([
      "1 Node and 1 secret are now Secret: those who know them are hiding them.",
      "1 Node and 1 secret are now Unknown: nobody in the World knows them, so View as leaves them out.",
      "1 Edge is now Little known: only some know it, and nothing says that they hide it.",
      "The Secret Label is gone. Who knows a Node is now set on its card, under Known by.",
    ]);
    expect(checkpointVersions(app.dataDir)).toEqual([old]);

    // The Nodes: what the Label and its list meant is now the Node's Known by, and the Label is gone.
    const labels = page.getByRole("list", { name: "Labels on this Node" }).locator(".label-chip > span");
    await selectNode(page, "The Cult");
    await expect(nodeKnownBy(page).badge).toHaveText("Secret");
    await expect(nodeKnownBy(page).summary).toHaveText("Known by Lady Ysra. They are hiding it.");
    await expect(labels).toHaveText(["Faction"]);
    await selectNode(page, "The Crypt");
    await expect(nodeKnownBy(page).badge).toHaveText("Unknown");
    await expect(labels).toHaveText(["Unsorted"]);

    // The Duke's secrets and Edges.
    await selectNode(page, "Duke Perrin");
    await expect(nodeKnownBy(page).badge).toHaveCount(0);
    const edge = (predicate: string) => page.locator("#index-card .edge-row", { hasText: predicate });
    await expect(edge("owns").locator(".audience-badge")).toHaveText("[Little known]");
    await expect(edge("owns").locator("p.known-by-summary")).toHaveText("Known by Lady Ysra.");
    await expect(edge("loves").locator(".audience-badge")).toHaveCount(0);
    const secrets = page.locator("details.card-secrets");
    await secrets.locator("summary").click();
    await expect(secrets.getByRole("textbox", { name: "Secret 1", exact: true })).toHaveValue("He gambles.");
    await expect(secrets.getByRole("textbox", { name: "Secret 2", exact: true })).toHaveValue("He is a changeling.");
    await expect(secrets.locator("p.known-by-summary")).toHaveText(["Known by Lady Ysra. They are hiding it.", NOBODY]);
  });
});
