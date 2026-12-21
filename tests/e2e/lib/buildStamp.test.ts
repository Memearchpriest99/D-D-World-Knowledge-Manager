import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { isCurrentBuild, recordBuild, rustSources, sourceStamp } from "./buildStamp.ts";

const FILES: Record<string, string> = {
  "src/App.tsx": "app",
  "src-tauri/src/main.rs": "fn main() {}",
  "src-tauri/build.rs": "build",
  "src-tauri/capabilities/default.json": "{}",
  "src-tauri/Cargo.toml": "tauri",
  "crates/world-engine/Cargo.toml": "engine",
  "crates/world-engine/src/lib.rs": "lib",
  "crates/world-engine/tests/support/mod.rs": "support",
  "package.json": "{}",
  "package-lock.json": "{}",
  "Cargo.toml": "workspace",
  "Cargo.lock": "lock",
};

function repo(t: { after(fn: () => void): void }, files = FILES): string {
  const root = mkdtempSync(path.join(tmpdir(), "stamp-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), text);
  }
  return root;
}

test("the same sources in two worktrees have different stamps", (t) => {
  assert.notEqual(sourceStamp(repo(t)), sourceStamp(repo(t)));
});

test("a stamp ignores mtimes, so touching a source changes nothing", (t) => {
  const root = repo(t);
  const before = sourceStamp(root);
  utimesSync(path.join(root, "src/App.tsx"), new Date(0), new Date(0));
  assert.equal(sourceStamp(root), before);
});

for (const name of Object.keys(FILES)) {
  test(`a change to ${name} changes the stamp`, (t) => {
    const root = repo(t);
    const before = sourceStamp(root);
    writeFileSync(path.join(root, name), "changed");
    assert.notEqual(sourceStamp(root), before);
  });
}

test("a removed source changes the stamp", (t) => {
  const root = repo(t);
  const before = sourceStamp(root);
  rmSync(path.join(root, "src/App.tsx"));
  assert.notEqual(sourceStamp(root), before);
});

test("the Rust sources to touch before a build", (t) => {
  const root = repo(t);
  const found = rustSources(root).map((file) => path.relative(root, file).split(path.sep).join("/"));
  assert.deepEqual(found.sort(), [
    "crates/world-engine/src/lib.rs",
    "crates/world-engine/tests/support/mod.rs",
    "src-tauri/build.rs",
    "src-tauri/src/main.rs",
  ]);
});

test("a build is current only with the same sources and the same outputs it recorded", (t) => {
  const root = repo(t);
  const exe = path.join(root, "app.exe");
  const seed = path.join(root, "seed.exe");
  const stamp = path.join(root, "app.exe.stamp.json");
  writeFileSync(exe, "app");
  writeFileSync(seed, "seed");
  assert.equal(isCurrentBuild(stamp, "a", [exe, seed]), false, "no stamp");
  recordBuild(stamp, "a", [exe, seed]);
  assert.equal(isCurrentBuild(stamp, "a", [exe, seed]), true);
  assert.equal(isCurrentBuild(stamp, "b", [exe, seed]), false, "other sources");
  writeFileSync(exe, "another worktree's app");
  assert.equal(isCurrentBuild(stamp, "a", [exe, seed]), false, "an output was overwritten");
  recordBuild(stamp, "a", [exe, seed]);
  rmSync(seed);
  assert.equal(isCurrentBuild(stamp, "a", [exe, seed]), false, "an output is missing");
});
