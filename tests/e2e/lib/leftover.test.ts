import assert from "node:assert/strict";
import { test } from "node:test";
import { isLeftover, type PortOwner } from "./leftover.ts";

const orphan: PortOwner = {
  pid: 10,
  name: "msedgewebview2.exe",
  commandLine: String.raw`"C:\Edge\msedgewebview2.exe" --user-data-dir="C:\my repo\target\e2e\runs\a-test\webview\EBWebView"`,
  parentName: null,
};

test("the browser process of a closed e2e app is a leftover, also when its parent's number was reused", () => {
  assert.equal(isLeftover(orphan), true);
  assert.equal(isLeftover({ ...orphan, parentName: "notepad.exe" }), true);
});

test("the browser process of an e2e app that still runs is not a leftover", () => {
  assert.equal(isLeftover({ ...orphan, parentName: "dm-world-app.exe" }), false);
});

test("another program's browser process, or another program with an e2e path, is not a leftover", () => {
  const other = String.raw`"C:\Edge\msedgewebview2.exe" --user-data-dir="C:\Users\dm\AppData\Local\app\EBWebView"`;
  assert.equal(isLeftover({ ...orphan, commandLine: other }), false);
  assert.equal(isLeftover({ ...orphan, name: "node.exe" }), false);
});
