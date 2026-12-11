import type { Page } from "@playwright/test";
import { test, expect, openSeededWorld } from "./harness";
import { readCanvas, selectNode } from "./helpers";

const SOURCE = { type: "source", description: "src/EgoGraph.tsx" };

/** Reads the canvas probe on every animation frame for `ms`, counting the samples taken and how many saw an
 * animation in flight. Started before the clicks, so it sees whatever the clicks start. */
function watchAnimation(page: Page, kind: "graph" | "tree", ms: number): Promise<{ animating: number; samples: number }> {
  return page.evaluate(
    ([k, duration]) =>
      new Promise<{ animating: number; samples: number }>((resolve) => {
        let animating = 0;
        let samples = 0;
        const end = performance.now() + duration;
        const frame = () => {
          const canvas = window.__e2e?.canvas(k as "graph" | "tree");
          if (canvas) {
            samples++;
            if (canvas.animating) animating++;
          }
          if (performance.now() < end) requestAnimationFrame(frame);
          else resolve({ animating, samples });
        };
        requestAnimationFrame(frame);
      }),
    [kind, ms] as const,
  );
}

test.describe("reduced motion", () => {
  test("with reduced motion emulated, Fit, zoom and reset skip their animations", { annotation: SOURCE }, async ({ app }) => {
    const page = app.page;
    // Emulated before the World opens, so both canvases read the setting when they mount.
    await page.emulateMedia({ reducedMotion: "reduce" });
    expect(await page.evaluate(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches)).toBe(true);

    await openSeededWorld(app);
    await selectNode(page, "Eldermarch");
    await expect.poll(async () => (await readCanvas(page, "graph"))?.nodes.length ?? 0).toBeGreaterThan(0);
    const controls = page.getByRole("group", { name: "Canvas controls" });
    const graph = watchAnimation(page, "graph", 4000);
    await controls.getByRole("button", { name: "Zoom in", exact: true }).click();
    await controls.getByRole("button", { name: "Fit", exact: true }).click();
    await controls.getByRole("button", { name: "Reset layout", exact: true }).click();
    expect(await graph).toMatchObject({ animating: 0 });
    expect((await graph).samples).toBeGreaterThan(0);

    await page.getByRole("radio", { name: "Tree", exact: true }).click();
    await page.getByRole("radio", { name: "All", exact: true }).click();
    await expect.poll(async () => (await readCanvas(page, "tree"))?.nodes.length ?? 0).toBeGreaterThan(3);
    const tree = watchAnimation(page, "tree", 4000);
    await controls.getByRole("button", { name: "Zoom in", exact: true }).click();
    await controls.getByRole("button", { name: "Fit", exact: true }).click();
    await controls.getByRole("button", { name: "Reset layout", exact: true }).click();
    expect(await tree).toMatchObject({ animating: 0 });
    expect((await tree).samples).toBeGreaterThan(0);
  });
});
