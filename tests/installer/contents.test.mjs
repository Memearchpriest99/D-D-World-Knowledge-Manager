import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync, readFileSync, existsSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parseSevenZipList, checkContents, checkForbidden, listDirectory, REQUIRED_ENTRIES, FORBIDDEN_ENTRIES } from "../../scripts/lib/installer-contents.mjs";

const repo = fileURLToPath(new URL("../..", import.meta.url));
const script = path.join(repo, "scripts", "inspect-installer.mjs");

// Output shape of `7z l -slt <archive>`: a header block, then a "----------" line, then one block per entry.
const SLT = `
7-Zip 24.09 (x64)

Scanning the drive for archives:
1 file, 1234 bytes (2 KiB)

Listing archive: DM World Knowledge Graph_0.1.0_x64-setup.exe

--
Path = DM World Knowledge Graph_0.1.0_x64-setup.exe
Type = nsis
Physical Size = 1234

----------
Path = dm-world-app.exe
Folder = 
Size = 9000
Packed Size = 4000

Path = LICENSE
Folder = 
Size = 11558

Path = uninstall.exe
Folder = 
Size = 100
`;

test("parseSevenZipList returns only the entries after the separator, with size", () => {
  const entries = parseSevenZipList(SLT);
  assert.deepEqual(entries, [
    { path: "dm-world-app.exe", size: 9000 },
    { path: "LICENSE", size: 11558 },
    { path: "uninstall.exe", size: 100 },
  ]);
});

test("checkContents reports every required entry that is absent, and accepts case and slash differences", () => {
  const present = [
    { path: "Dm-World-App.exe", size: 1 },
    { path: "LICENSE", size: 1 },
  ];
  const required = [
    { id: "app", label: "app", path: "dm-world-app.exe" },
    { id: "licence", label: "licence", path: "LICENSE" },
    { id: "font", label: "font licence", path: "licences/OFL.txt" },
  ];
  assert.deepEqual(checkContents(present, required).missing.map((m) => m.id), ["font"]);
  assert.deepEqual(checkContents(present.slice(0, 1), required).missing.map((m) => m.id), ["licence", "font"]);
});

test("checkContents treats an empty licence text as missing", () => {
  const required = [{ id: "licence", label: "licence", path: "LICENSE" }];
  const result = checkContents([{ path: "LICENSE", size: 0 }], required);
  assert.deepEqual(result.missing.map((m) => m.id), ["licence"]);
});

test("the default required list names the app executable and the app licence", () => {
  const ids = REQUIRED_ENTRIES.map((r) => r.id);
  assert.ok(ids.includes("app"));
  assert.ok(ids.includes("licence"));
});

test("the required list names the font notices, the OFL text and the CC BY-SA 4.0 text", () => {
  const ids = REQUIRED_ENTRIES.map((r) => r.id);
  for (const id of ["font-notices", "ofl", "cc-by-sa"]) assert.ok(ids.includes(id), `missing required id ${id}`);
});

test("checkContents reports a missing font licence text by its id", () => {
  const present = REQUIRED_ENTRIES.filter((r) => r.id !== "cc-by-sa").map((r) => ({ path: r.path, size: 1 }));
  const result = checkContents(present);
  assert.deepEqual(result.missing.map((m) => m.id), ["cc-by-sa"]);
});

test("every font licence entry is bundled by tauri.conf.json from a non-empty repo file", () => {
  const conf = JSON.parse(readFileSync(path.join(repo, "src-tauri", "tauri.conf.json"), "utf8"));
  const resources = conf.bundle.resources;
  const fontIds = ["font-notices", "ofl", "cc-by-sa"];
  for (const id of fontIds) {
    const entry = REQUIRED_ENTRIES.find((r) => r.id === id);
    assert.ok(entry, `no required entry ${id}`);
    const source = Object.keys(resources).find((src) => resources[src] === entry.path);
    assert.ok(source, `tauri.conf.json bundle.resources does not ship ${entry.path}`);
    const file = path.join(repo, "src-tauri", source);
    assert.ok(existsSync(file) && statSync(file).size > 0, `${source} is missing or empty`);
  }
});

test("listDirectory lists files recursively with forward slashes", () => {
  const root = mkdtempSync(path.join(tmpdir(), "installer-dir-"));
  try {
    mkdirSync(path.join(root, "licences"), { recursive: true });
    writeFileSync(path.join(root, "dm-world-app.exe"), "x");
    writeFileSync(path.join(root, "licences", "OFL.txt"), "text");
    const entries = listDirectory(root).sort((a, b) => a.path.localeCompare(b.path));
    assert.deepEqual(entries.map((e) => e.path), ["dm-world-app.exe", "licences/OFL.txt"]);
    assert.equal(entries[1].size, 4);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the script exits 0 for a folder holding every required entry and 1 naming what is missing", () => {
  const root = mkdtempSync(path.join(tmpdir(), "installer-script-"));
  try {
    const required = REQUIRED_ENTRIES;
    for (const r of required) {
      mkdirSync(path.dirname(path.join(root, r.path)), { recursive: true });
      writeFileSync(path.join(root, r.path), "content");
    }
    const ok = spawnSync(process.execPath, [script, root], { encoding: "utf8" });
    assert.equal(ok.status, 0, ok.stderr + ok.stdout);

    rmSync(path.join(root, required[0].path));
    const bad = spawnSync(process.execPath, [script, root], { encoding: "utf8" });
    assert.equal(bad.status, 1);
    assert.match(bad.stderr + bad.stdout, new RegExp(required[0].path.replace(/[.]/g, "\\.")));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the script refuses a missing target with exit 2", () => {
  const bad = spawnSync(process.execPath, [script, path.join(tmpdir(), "does-not-exist-installer")], { encoding: "utf8" });
  assert.equal(bad.status, 2);
});

test("the script refuses an MSI with exit 2, because 7-Zip lists an MSI as one entry", () => {
  const root = mkdtempSync(path.join(tmpdir(), "installer-msi-"));
  try {
    const msi = path.join(root, "setup.msi");
    writeFileSync(msi, "not really an msi");
    const run = spawnSync(process.execPath, [script, msi], { encoding: "utf8" });
    assert.equal(run.status, 2);
    assert.match(run.stderr, /MSI/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the installer never carries the test-only fake engine, whatever its folder", () => {
  assert.ok(FORBIDDEN_ENTRIES.some((f) => f.id === "fake-engine"));
  const packaged = [{ path: "bin/Fake-Llama-Server.exe", size: 1 }];
  assert.deepEqual(checkForbidden(packaged).present.map((f) => f.id), ["fake-engine"]);
  assert.deepEqual(checkForbidden([{ path: "dm-world-app.exe", size: 1 }]).present, []);
});

test("tauri.conf.json names no test-only fake engine in its bundle", () => {
  const conf = JSON.parse(readFileSync(path.join(repo, "src-tauri", "tauri.conf.json"), "utf8"));
  const bundle = JSON.stringify(conf.bundle).toLowerCase();
  for (const f of FORBIDDEN_ENTRIES) {
    const name = path.basename(f.path, ".exe").toLowerCase();
    assert.ok(!bundle.includes(name), `tauri.conf.json bundle names ${name}`);
  }
});

test("the script exits 1 and names the fake engine when it is in the folder", () => {
  const root = mkdtempSync(path.join(tmpdir(), "installer-fake-"));
  try {
    for (const r of REQUIRED_ENTRIES) {
      mkdirSync(path.dirname(path.join(root, r.path)), { recursive: true });
      writeFileSync(path.join(root, r.path), "content");
    }
    mkdirSync(path.join(root, "bin"), { recursive: true });
    writeFileSync(path.join(root, "bin", "fake-llama-server.exe"), "x");
    const run = spawnSync(process.execPath, [script, root], { encoding: "utf8" });
    assert.equal(run.status, 1, run.stderr + run.stdout);
    assert.match(run.stderr + run.stdout, /fake-llama-server/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
