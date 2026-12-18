// Pure helpers for scripts/inspect-installer.mjs: read the file list of an installer (via 7-Zip's listing)
// or of a staging folder, and check it holds every entry the release must ship.
import { readdirSync, statSync } from "node:fs";
import path from "node:path";

// Entries the Windows installer must contain. `path` is relative to the install root, forward slashes.
// Matching ignores case and slash direction. Add an entry here when a document says something must ship.
export const REQUIRED_ENTRIES = [
  { id: "app", label: "app executable", path: "dm-world-app.exe" },
  { id: "licence", label: "app licence text (Apache-2.0)", path: "LICENSE" },
  { id: "font-notices", label: "third-party font notices", path: "licences/THIRD-PARTY-NOTICES.txt" },
  { id: "ofl", label: "SIL OFL 1.1 text (Alegreya)", path: "licences/OFL-1.1.txt" },
  { id: "cc-by-sa", label: "CC BY-SA 4.0 legal text (Nodesto Caps Condensed)", path: "licences/CC-BY-SA-4.0-legalcode.txt" },
];

// Files the installer must never carry, wherever they sit in the folder. The fake llama-server is a test build of
// the inference engine (ticket 30); the real engine is downloaded, never packaged.
export const FORBIDDEN_ENTRIES = [
  { id: "fake-engine", label: "test-only fake llama-server", path: "fake-llama-server.exe" },
];

const normalise = (p) => p.replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();

// Parses `7z l -slt <archive>` output. Entries are the blocks after the line of dashes; the archive's own
// header block (before the dashes) is skipped. Folders are dropped.
export function parseSevenZipList(text) {
  const lines = text.split(/\r?\n/);
  const sep = lines.findIndex((l) => /^-{10,}$/.test(l.trim()));
  if (sep < 0) return [];
  const entries = [];
  let current = null;
  const flush = () => {
    if (current && current.path && current.folder !== "+") {
      entries.push({ path: current.path.replace(/\\/g, "/"), size: current.size });
    }
    current = null;
  };
  for (const line of lines.slice(sep + 1)) {
    if (line.trim() === "") {
      flush();
      continue;
    }
    const m = /^(\w[\w ]*?) = ?(.*)$/.exec(line);
    if (!m) continue;
    if (m[1] === "Path") {
      flush();
      current = { path: m[2], size: 0, folder: "" };
    } else if (current && m[1] === "Size") {
      current.size = Number(m[2]) || 0;
    } else if (current && m[1] === "Folder") {
      current.folder = m[2];
    }
  }
  flush();
  return entries;
}

// Lists every file under `root` (recursively) as { path, size }.
export function listDirectory(root, rel = "") {
  const out = [];
  for (const name of readdirSync(path.join(root, rel))) {
    const childRel = rel === "" ? name : `${rel}/${name}`;
    const full = path.join(root, childRel);
    if (statSync(full).isDirectory()) {
      out.push(...listDirectory(root, childRel));
    } else {
      out.push({ path: childRel, size: statSync(full).size });
    }
  }
  return out;
}

// Returns { missing } listing each required entry with no matching non-empty file in `entries`.
export function checkContents(entries, required = REQUIRED_ENTRIES) {
  const found = new Map(entries.map((e) => [normalise(e.path), e.size]));
  const missing = required.filter((r) => !((found.get(normalise(r.path)) ?? 0) > 0));
  return { missing };
}

// Returns { present } listing each forbidden entry that some file in `entries` has as its name, in any folder.
export function checkForbidden(entries, forbidden = FORBIDDEN_ENTRIES) {
  const names = new Set(entries.map((e) => normalise(e.path).split("/").pop()));
  const present = forbidden.filter((f) => names.has(normalise(f.path).split("/").pop()));
  return { present };
}
