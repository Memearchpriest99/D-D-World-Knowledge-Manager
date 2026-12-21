import { test } from "node:test";
import assert from "node:assert/strict";
import { runsOnHiddenDesktop, startedThroughLauncher } from "./launch.ts";

test("a local Windows run goes to the hidden desktop", () => {
  assert.equal(runsOnHiddenDesktop("win32", {}), true);
});

test("E2E_SHOW_WINDOW puts the run on the user's desktop to watch", () => {
  assert.equal(runsOnHiddenDesktop("win32", { E2E_SHOW_WINDOW: "1" }), false);
});

test("a CI runner runs on its own desktop: nobody can see it and the hidden desktop fails there", () => {
  assert.equal(runsOnHiddenDesktop("win32", { CI: "true" }), false);
});

test("other platforms never use the hidden desktop", () => {
  assert.equal(runsOnHiddenDesktop("linux", {}), false);
});

test("the suite may start on Windows only through npm run e2e or on a CI runner", () => {
  assert.equal(startedThroughLauncher("win32", {}), false);
  assert.equal(startedThroughLauncher("win32", { E2E_HIDDEN_DESKTOP: "1" }), true);
  assert.equal(startedThroughLauncher("win32", { E2E_SHOW_WINDOW: "1" }), true);
  assert.equal(startedThroughLauncher("win32", { CI: "true" }), true);
  assert.equal(startedThroughLauncher("linux", {}), true);
});
