// Pins when the World's UI key changes, so that a restore remounts the whole UI.
import { test } from "node:test";
import assert from "node:assert/strict";
import { reloadKey } from "../../src/reloadKey.ts";

test("the key is stable while the World is not restored", () => {
  assert.equal(reloadKey("C:/worlds/a.world", 0), reloadKey("C:/worlds/a.world", 0));
});

test("each restore gives the World a new key, so its whole UI remounts", () => {
  assert.notEqual(reloadKey("C:/worlds/a.world", 0), reloadKey("C:/worlds/a.world", 1));
  assert.notEqual(reloadKey("C:/worlds/a.world", 1), reloadKey("C:/worlds/a.world", 2));
});

test("different Worlds never share a key", () => {
  assert.notEqual(reloadKey("C:/worlds/a.world", 0), reloadKey("C:/worlds/b.world", 0));
});
