// Pins the Tauri version checker: minor-line comparison, missing packages and duplicate crates.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  minorOf,
  parseCargoLockVersions,
  parsePackageLockVersions,
  checkTauriVersions,
} from "../../scripts/lib/versions.mjs";

// The npm @tauri-apps packages and the Rust tauri crates must share a minor line (2.12 here).
// Expected values are literals taken from the lock files' shapes, not computed by the code.

test("minorOf keeps major.minor of a plain or range-prefixed version", () => {
  assert.equal(minorOf("2.12.5"), "2.12");
  assert.equal(minorOf("^2.8.4"), "2.8");
  assert.equal(minorOf("~2.12.6"), "2.12");
  assert.equal(minorOf("0.9.1"), "0.9");
});

test("parseCargoLockVersions reads each package's version by name", () => {
  const lock = [
    "version = 4",
    "",
    "[[package]]",
    'name = "serde"',
    'version = "1.0.200"',
    'source = "registry+https://github.com/rust-lang/crates.io-index"',
    "",
    "[[package]]",
    'name = "tauri"',
    'version = "2.12.7"',
    "",
  ].join("\n");
  const versions = parseCargoLockVersions(lock);
  assert.deepEqual(versions.get("tauri"), ["2.12.7"]);
  assert.deepEqual(versions.get("serde"), ["1.0.200"]);
  assert.equal(versions.has("tauri-plugin-dialog"), false);
});

test("parsePackageLockVersions reads the installed version of each node_modules package", () => {
  const lock = {
    lockfileVersion: 3,
    packages: {
      "": { name: "app" },
      "node_modules/@tauri-apps/api": { version: "2.12.5" },
      "node_modules/@tauri-apps/cli": { version: "2.12.6" },
    },
  };
  const versions = parsePackageLockVersions(lock);
  assert.equal(versions.get("@tauri-apps/api"), "2.12.5");
  assert.equal(versions.get("@tauri-apps/cli"), "2.12.6");
  assert.equal(versions.has(""), false);
});

test("checkTauriVersions reports nothing when every pair shares a minor line", () => {
  const problems = checkTauriVersions({
    npm: new Map([
      ["@tauri-apps/api", "2.12.5"],
      ["@tauri-apps/cli", "2.12.6"],
      ["@tauri-apps/plugin-dialog", "2.8.4"],
    ]),
    crates: new Map([
      ["tauri", ["2.12.7"]],
      ["tauri-plugin-dialog", ["2.8.4"]],
    ]),
  });
  assert.deepEqual(problems, []);
});

test("checkTauriVersions names the package and both versions when a minor line differs", () => {
  const problems = checkTauriVersions({
    npm: new Map([
      ["@tauri-apps/api", "2.11.0"],
      ["@tauri-apps/cli", "2.12.6"],
    ]),
    crates: new Map([["tauri", ["2.12.7"]]]),
  });
  assert.equal(problems.length, 1);
  assert.match(problems[0], /@tauri-apps\/api 2\.11\.0/);
  assert.match(problems[0], /tauri 2\.12\.7/);
});

test("checkTauriVersions fails when a required package or crate is missing", () => {
  const problems = checkTauriVersions({
    npm: new Map([["@tauri-apps/api", "2.12.5"]]),
    crates: new Map(),
  });
  assert.ok(problems.some((p) => /@tauri-apps\/cli/.test(p)), "missing npm cli is reported");
  assert.ok(problems.some((p) => /crate tauri/.test(p)), "missing crate tauri is reported");
});

test("the dialog pair is skipped when the plugin is not in either lock file", () => {
  const problems = checkTauriVersions({
    npm: new Map([
      ["@tauri-apps/api", "2.12.5"],
      ["@tauri-apps/cli", "2.12.6"],
    ]),
    crates: new Map([["tauri", ["2.12.7"]]]),
  });
  assert.deepEqual(problems, []);
});

test("checkTauriVersions reports a crate that appears at two versions", () => {
  const problems = checkTauriVersions({
    npm: new Map([
      ["@tauri-apps/api", "2.12.5"],
      ["@tauri-apps/cli", "2.12.6"],
    ]),
    crates: new Map([["tauri", ["2.12.7", "2.11.0"]]]),
  });
  assert.equal(problems.length, 1);
  assert.match(problems[0], /tauri/);
});
