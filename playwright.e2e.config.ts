// End-to-end suite: the real Tauri app driven over the Chrome DevTools Protocol. Run it with npm run e2e.
import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "tests/e2e",
  testMatch: "**/*.e2e.ts",
  // One app window at a time: every test launches its own app and World.
  workers: 1,
  fullyParallel: false,
  retries: 0,
  // On CI stop at the first failure: a broken launch fails all 24 tests the same way and each waits 30 s.
  maxFailures: process.env.CI ? 1 : 0,
  timeout: 90_000,
  globalSetup: "./tests/e2e/global-setup.ts",
  outputDir: "target/e2e/playwright-output",
  reporter: [["list"]],
});
