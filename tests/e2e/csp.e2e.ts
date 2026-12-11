// The content-security policy (ADR 0006) keeps the webview from reaching anything but the app's own IPC.
// A local HTTP server stands in for a remote host: the page must never reach it.
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { test, expect, openSeededWorld } from "./harness";

test("a page-level request to another origin is blocked by the policy", async ({ app }) => {
  let hits = 0;
  const server = createServer((_req, res) => {
    hits += 1;
    res.writeHead(200, { "access-control-allow-origin": "*", "content-type": "image/gif" });
    res.end("x");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/probe`;
  try {
    await openSeededWorld(app);
    const outcome = await app.page.evaluate(async (target) => {
      const fetched = await fetch(target, { mode: "no-cors" }).then(
        () => "reached",
        () => "blocked",
      );
      const image = await new Promise<string>((resolve) => {
        const img = new Image();
        img.onload = () => resolve("reached");
        img.onerror = () => resolve("blocked");
        img.src = target;
      });
      return { fetched, image };
    }, url);
    expect(outcome).toEqual({ fetched: "blocked", image: "blocked" });
    expect(hits).toBe(0);
    // The app's own IPC still works under the policy: the World opened.
    await expect(app.page.getByRole("heading", { name: "Eldermarch", level: 1 })).toBeVisible();
  } finally {
    server.close();
  }
});
