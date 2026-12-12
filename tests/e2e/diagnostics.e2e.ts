import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { test, expect, openSeededWorld, type AppSession } from "./harness";
import { openSettings } from "./helpers";

/** The JSON lines the app has logged so far. */
function logLines(app: AppSession): Record<string, unknown>[] {
  const text = readFileSync(path.join(app.dataDir, "logs", "app.jsonl"), "utf8");
  return text
    .split("\n")
    .filter((l) => l.trim() !== "")
    .map((l) => JSON.parse(l));
}

/** The names of the entries of a zip, read from its central directory. */
function zipEntryNames(file: string): string[] {
  const bytes = readFileSync(file);
  let eocd = bytes.length - 22;
  while (eocd >= 0 && bytes.readUInt32LE(eocd) !== 0x06054b50) eocd--;
  const count = bytes.readUInt16LE(eocd + 10);
  let at = bytes.readUInt32LE(eocd + 16);
  const names: string[] = [];
  for (let i = 0; i < count; i++) {
    const nameLength = bytes.readUInt16LE(at + 28);
    const extra = bytes.readUInt16LE(at + 30);
    const comment = bytes.readUInt16LE(at + 32);
    names.push(bytes.toString("utf8", at + 46, at + 46 + nameLength));
    at += 46 + nameLength + extra + comment;
  }
  return names;
}

test("opening a World leaves a ui line and an engine command line in the log", async ({ app }) => {
  await openSeededWorld(app);
  await expect
    .poll(() => logLines(app).some((l) => l.origin === "ui" && l.event === "world.open"))
    .toBe(true);
  const lines = logLines(app);
  expect(lines.some((l) => l.origin === "engine" && l.event === "command" && l.command === "open_world" && l.ok === true)).toBe(true);
  const launch = lines.find((l) => l.event === "launch");
  expect(launch?.app_version).toBeTruthy();
  // The default log holds no lore: the seeded World's name is not in it.
  expect(JSON.stringify(lines)).not.toContain(app.worldName);
});

test("Export diagnostic bundle names the saved zip, which holds no World file", async ({ app }) => {
  await openSeededWorld(app);
  await openSettings(app.page);
  await app.page.locator("summary", { hasText: "Diagnostics" }).click();
  await app.page.getByRole("button", { name: "Export diagnostic bundle" }).click();
  const status = app.page.getByRole("status").filter({ hasText: "Saved the diagnostic bundle to" });
  await expect(status).toBeVisible();
  const text = (await status.textContent()) ?? "";
  const saved = /to (.+\.zip)\./.exec(text)?.[1];
  expect(saved, text).toBeTruthy();
  expect(saved!.startsWith(app.dataDir)).toBe(true);
  const names = zipEntryNames(saved!);
  expect(names).toContain("system-info.json");
  expect(names).toContain("logs/app.jsonl");
  expect(names.some((n) => n.endsWith(".world"))).toBe(false);
  expect(readdirSync(path.join(app.dataDir, "worlds")).some((f) => f.endsWith(".world"))).toBe(true);
});

test.describe("after a run that did not end cleanly", () => {
  test.use({ previousRunCrashed: true });

  test("the start screen offers the bundle and names where it was saved", async ({ app }) => {
    const offer = app.page.getByRole("alert", { name: "Diagnostic bundle offer" });
    await expect(offer).toContainText("did not close properly");
    await offer.getByRole("button", { name: "Save diagnostic bundle" }).click();
    await expect(offer.getByRole("status")).toContainText("Saved the diagnostic bundle to");
  });
});
