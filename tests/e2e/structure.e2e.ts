// The World screen's landmarks, heading outline, text size and Node row height, read from the real app.
import { test, expect, openSeededWorld } from "./harness";

test("the World screen exposes named sidebar, canvas and card landmarks", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await expect(page.getByRole("complementary", { name: "Sidebar" })).toBeVisible();
  await expect(page.getByRole("main", { name: "Canvas" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Index card" })).toBeVisible();
  // The landmarks are the only main region: the sidebar and card are not inside it.
  await expect(page.getByRole("main")).toHaveCount(1);
  await expect(page.getByRole("complementary", { name: "Sidebar" }).getByRole("heading", { name: "Nodes", exact: true })).toBeVisible();
  // The card has content only once a Node is open, so open the first one.
  await page.locator("[data-node-item] button").first().click();
  // The card is headed by the Node's own title (level 2), so the card's heading is the title input's value.
  const cardTitle = await page.locator("#index-card .card-title").inputValue();
  await expect(page.getByRole("region", { name: "Index card" }).getByRole("heading", { name: cardTitle, exact: true })).toBeVisible();
  await expect(page.getByRole("region", { name: "Index card" }).getByRole("heading", { name: "Edges" })).toBeVisible();
});

test("the World name is shown once in the header, and the path is a tooltip", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  const heading = page.getByRole("heading", { level: 1, name: "Eldermarch", exact: true });
  await expect(heading).toBeVisible();
  await expect(heading).toHaveAttribute("title", /\.world$/);
  // The header text holds the name once and no path; the status line does not repeat it.
  const headerText = (await page.locator(".world-head").textContent()) ?? "";
  expect(headerText.split("Eldermarch").length - 1).toBe(1);
  expect(headerText).not.toContain("\\");
  await expect(page.getByRole("status").filter({ hasText: "Eldermarch" })).toHaveCount(0);
});

test("the World screen has one level-1 heading and no skipped levels", async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  await page.locator("[data-node-item] button").first().click();
  const cardTitle = await page.locator("#index-card .card-title").inputValue();
  await expect(page.getByRole("region", { name: "Index card" }).getByRole("heading", { name: cardTitle, exact: true })).toBeVisible();
  // Visible headings in document order. Closed dialogs (the hidden Settings and Restore dialogs) are skipped.
  const levels = await page.evaluate(() =>
    [...document.querySelectorAll("h1, h2, h3, h4, h5, h6")]
      .filter((el) => el.getClientRects().length > 0)
      .map((el) => ({ level: Number(el.tagName[1]), text: (el.textContent ?? "").trim() })),
  );
  const firstLevel = levels.filter((h) => h.level === 1);
  expect(firstLevel).toEqual([{ level: 1, text: "Eldermarch" }]);
  expect(levels[0]?.level).toBe(1);
  // Panels are level 2 (the sidebar's Nodes and the canvas and card panels); card sections are level 3.
  const levelOf = (text: string) => levels.find((h) => h.text === text)?.level;
  expect(levelOf("Nodes")).toBe(2);
  expect(levelOf("Neighbourhood")).toBe(2);
  expect(levels.filter((h) => h.text === cardTitle && h.level === 2)).toHaveLength(1);
  expect(levelOf("Edges")).toBe(3);
  for (let i = 1; i < levels.length; i++) {
    const prev = levels[i - 1].level;
    const cur = levels[i].level;
    expect(cur, `heading "${levels[i].text}" skips from level ${prev}`).toBeLessThanOrEqual(prev + 1);
  }
});

test("the World screen text is at least 12px and body text is 15px", async ({ app }) => {
  await openSeededWorld(app);
  const sizes = await app.page.evaluate(() => {
    const out: { text: string; px: number }[] = [];
    for (const el of document.querySelectorAll("body *")) {
      const hasText = [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && (n.textContent ?? "").trim() !== "");
      if (!hasText || el.getClientRects().length === 0) continue;
      out.push({ text: (el.textContent ?? "").trim().slice(0, 40), px: parseFloat(getComputedStyle(el).fontSize) });
    }
    return out;
  });
  expect(sizes.length).toBeGreaterThan(0);
  const small = sizes.filter((s) => s.px < 12);
  expect(small, "text below 12px").toEqual([]);
  expect(await app.page.evaluate(() => parseFloat(getComputedStyle(document.body).fontSize))).toBe(15);
});

test("Node rows are two lines at the default sidebar width", async ({ app }) => {
  await openSeededWorld(app);
  const rows = app.page.locator("[data-node-item]");
  await expect(rows.nth(1)).toBeVisible();
  const heights = await rows.evaluateAll((items) =>
    items.map((li) => ({
      row: li.getBoundingClientRect().height,
      title: (li.querySelector(".node-row-title") as HTMLElement).getBoundingClientRect().height,
      hook: ((li.querySelector(".node-row-hook") as HTMLElement | null)?.getBoundingClientRect().height ?? 0),
    })),
  );
  for (const h of heights) {
    // One line of title with chips, one line of hook: each band is about one line tall, so the row is about two.
    expect(h.title, "title row wraps").toBeLessThanOrEqual(30);
    expect(h.hook, "hook row wraps").toBeLessThanOrEqual(30);
    expect(h.row, "Node row is taller than two lines").toBeLessThanOrEqual(68);
  }
});

test("Tab visits the World header's enabled buttons in document order", { annotation: { type: "source", description: "src/App.tsx" } }, async ({ app }) => {
  await openSeededWorld(app);
  const page = app.page;
  const enabled = page.locator(".world-head button:not([disabled])");
  const count = await enabled.count();
  expect(count, "Shortcuts, Settings and the World menu are always enabled").toBeGreaterThanOrEqual(3);
  await enabled.first().focus();
  // Index of the focused button among the header's enabled buttons, or -1 when focus has left them.
  const focusedIndex = () =>
    page.evaluate(() => {
      const list = [...document.querySelectorAll(".world-head button:not([disabled])")];
      return list.indexOf(document.activeElement as HTMLButtonElement);
    });
  expect(await focusedIndex()).toBe(0);
  for (let i = 1; i < count; i++) {
    await page.keyboard.press("Tab");
    expect(await focusedIndex(), `Tab stop ${i + 1} of the header`).toBe(i);
  }
});
