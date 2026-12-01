// Pins what the front end sends to the log and what it tells the DM about the diagnostic bundle.
import { test } from "node:test";
import assert from "node:assert/strict";
import { bundleNotice, crashPrompt, describeThrown, errorEntry, VERBOSE_AI_WARNING } from "../../src/diagnostics.ts";

test("an Error keeps its name, message and stack", () => {
  const error = describeThrown(new TypeError("boom"));
  assert.equal(error.name, "TypeError");
  assert.equal(error.message, "boom");
  assert.ok(error.stack);
  assert.equal(error.thrown, undefined);
});

test("a thrown string (a rejected engine command) is sent as thrown, never as a message", () => {
  const error = describeThrown("Moving Velmora into Crypt would close a loop");
  assert.equal(error.thrown, "Moving Velmora into Crypt would close a loop");
  assert.equal(error.message, undefined);
});

test("a component stack rides along with the error", () => {
  assert.equal(errorEntry("ui.render-error", new Error("x"), "at Nodes").error?.componentStack, "at Nodes");
  assert.equal(errorEntry("ui.render-error", new Error("x")).level, "error");
});

test("the saved-bundle notice names the whole path and says nothing was uploaded", () => {
  const notice = bundleNotice("C:\\Users\\friend\\Desktop\\dm-world-diagnostics-20261201-101500.zip");
  assert.ok(notice.includes("C:\\Users\\friend\\Desktop\\dm-world-diagnostics-20261201-101500.zip"));
  assert.match(notice, /Nothing was uploaded/);
});

test("the crash prompt appears only after an unclean exit or a panic", () => {
  assert.equal(crashPrompt({ unclean: false, panicked: false }), null);
  assert.match(crashPrompt({ unclean: true, panicked: false }) ?? "", /did not close properly/);
  assert.match(crashPrompt({ unclean: true, panicked: true }) ?? "", /internal error/);
});

test("the verbose AI warning mentions secrets", () => {
  assert.match(VERBOSE_AI_WARNING, /secrets/);
});
