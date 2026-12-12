// One-line explanations of domain terms (ticket 08): a Stub explains itself on keyboard focus and on hover, is linked
// to its explanation for screen readers, and Escape dismisses it.
import { test, expect, type AppSession } from "./harness";

const SOURCE = { type: "source", description: "src/VocabHint.tsx" };

// Opens the start screen and creates a blank World, as the empty-state spec does.
async function createBlankWorld(app: AppSession, name: string) {
  const { page } = app;
  await page.waitForSelector("main.start", { timeout: 30_000 });
  await page.getByRole("textbox", { name: "World name" }).fill(name);
  await page.getByRole("button", { name: "Create World" }).click();
  await page.waitForSelector(".world", { timeout: 30_000 });
}

test.describe("vocabulary hints", () => {
  test("a Stub explains itself on focus and on hover, is linked for screen readers, and Escape dismisses it", { annotation: SOURCE }, async ({ app }) => {
    const { page } = app;
    await createBlankWorld(app, "Quietvale Hints");
    await page.locator("#new-node-title").fill("Quillmarsh");
    const sidebar = page.getByRole("complementary", { name: "Sidebar" });
    await sidebar.getByRole("button", { name: "Create Node" }).click();

    const stub = sidebar.locator(".chip-stub");
    const bubble = stub.locator(".vocab-hint-bubble");
    await expect(stub).toContainText("Stub");
    await expect(bubble).toBeHidden();

    // Keyboard focus opens the explanation.
    await stub.focus();
    await expect(bubble).toBeVisible();
    await expect(bubble).toHaveText("Stub: a Node with a title but no hook, traits or DM Secrets yet.");

    // The explanation is the element the chip describes, so a screen reader announces it on focus.
    const described = await stub.evaluate((el) => document.getElementById(el.getAttribute("aria-describedby") ?? "")?.textContent ?? "");
    expect(described).toContain("Stub:");

    // Escape dismisses it and leaves the focus where it was.
    await page.keyboard.press("Escape");
    await expect(bubble).toBeHidden();
    await expect(stub).toBeFocused();

    // Hover opens it too.
    await page.mouse.move(0, 0);
    await stub.hover();
    await expect(bubble).toBeVisible();
  });
});
