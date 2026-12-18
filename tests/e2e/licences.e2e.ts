// The Licences section of the Settings dialog (ticket 32, ADR 0013 condition 4): reached and used by keyboard, with each
// notice's text opened read-only, and a notice that is not on disk shown as missing.
import { test, expect, openSeededWorld } from "./harness";

test("the Licences section opens from the keyboard and shows one notice's text read-only", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  // The gear, focused and opened with Enter: the keyboard path, not a click.
  await page.getByRole("button", { name: "Settings", exact: true }).focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();

  const licences = dialog.getByRole("region", { name: "Licences", exact: true });
  await expect(licences.getByRole("heading", { name: "DM World Knowledge Graph (this app)" })).toBeVisible();
  await expect(licences).toContainText("Licence: Apache-2.0");

  // The app's own third-party notices: focused, opened with Enter, shown read-only.
  const notices = licences.getByRole("button", { name: "Show licence text for THIRD-PARTY-NOTICES.txt", exact: true });
  await notices.focus();
  await page.keyboard.press("Enter");
  const text = licences.getByRole("textbox", { name: "Licence text: THIRD-PARTY-NOTICES.txt" });
  await expect(text).toBeVisible();
  await expect(text).toHaveAttribute("readonly", "");
  await expect(text).toHaveValue(/This app bundles two font families/);
  // The toggle's name says what the next press does, so once open it reads "Hide".
  await expect(licences.getByRole("button", { name: "Hide licence text for THIRD-PARTY-NOTICES.txt", exact: true })).toHaveAttribute(
    "aria-expanded",
    "true",
  );

  // A model's notice with no model installed is shown as missing, not as an empty text.
  const model = licences.getByRole("button", { name: "Show licence text for LICENSE-Qwen3.5-2B.txt", exact: true });
  await model.focus();
  await page.keyboard.press("Enter");
  await expect(licences.getByRole("status").filter({ hasText: "is missing from the model folder" })).toBeVisible();

  // The Terms section says that no terms exist yet, as a plain placeholder.
  await expect(licences.getByRole("region", { name: "Terms" })).toContainText("No end-user terms have been added yet");
});
