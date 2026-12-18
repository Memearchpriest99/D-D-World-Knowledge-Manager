// Lists what is inside a built installer (or a staging folder) and fails when a required entry is missing.
// Opt-in: not part of scripts/check.sh. Run after `npx tauri build`, see docs/clean-machine-checklist.md.
//
// Usage: node scripts/inspect-installer.mjs <installer.exe | folder>
//   Installer: listed with 7-Zip (`7z l -slt`). Nothing is extracted or run.
//   Folder:    listed recursively (e.g. the NSIS staging folder under target/release/nsis).
// 7-Zip is found from $SEVEN_ZIP, then "C:/Program Files/7-Zip/7z.exe", then PATH.
// Exit: 0 all required entries present, 1 a required entry is missing or empty, 2 usage or tool error.
import { existsSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { checkContents, checkForbidden, listDirectory, parseSevenZipList, REQUIRED_ENTRIES } from "./lib/installer-contents.mjs";

export function findSevenZip(env = process.env, exists = existsSync) {
  if (env.SEVEN_ZIP) return env.SEVEN_ZIP;
  const known = "C:/Program Files/7-Zip/7z.exe";
  if (exists(known)) return known;
  return "7z";
}

export function listInstaller(file, sevenZip) {
  const run = spawnSync(sevenZip, ["l", "-slt", "-bd", "--", file], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (run.error) throw new Error(`cannot run 7-Zip (${sevenZip}): ${run.error.message}. Set SEVEN_ZIP to its path.`);
  if (run.status !== 0) throw new Error(`7-Zip could not list ${file} (exit ${run.status}): ${run.stderr.trim()}`);
  return parseSevenZipList(run.stdout);
}

function main(argv) {
  const target = argv[0];
  if (!target) {
    console.error("usage: node scripts/inspect-installer.mjs <installer.exe | folder>");
    return 2;
  }
  if (!existsSync(target)) {
    console.error(`inspect-installer: not found: ${target}`);
    return 2;
  }
  if (!statSync(target).isDirectory() && /\.msi$/i.test(target)) {
    console.error("inspect-installer: 7-Zip lists an MSI as one entry, so its contents cannot be read here. Inspect the NSIS .exe or a staging folder.");
    return 2;
  }
  let entries;
  try {
    entries = statSync(target).isDirectory()
      ? listDirectory(target)
      : listInstaller(target, findSevenZip());
  } catch (err) {
    console.error(`inspect-installer: ${err.message}`);
    return 2;
  }
  entries.sort((a, b) => a.path.localeCompare(b.path));
  console.log(`${target}: ${entries.length} entries`);
  for (const e of entries) console.log(`  ${String(e.size).padStart(12)}  ${e.path}`);

  const { missing } = checkContents(entries, REQUIRED_ENTRIES);
  if (missing.length > 0) {
    for (const m of missing) console.error(`MISSING: ${m.label} (${m.path})`);
    console.error(`inspect-installer: ${missing.length} required entr${missing.length === 1 ? "y" : "ies"} missing`);
    return 1;
  }
  const { present } = checkForbidden(entries);
  if (present.length > 0) {
    for (const p of present) console.error(`PACKAGED: ${p.label} (${p.path})`);
    console.error(`inspect-installer: ${present.length} entr${present.length === 1 ? "y" : "ies"} that must not ship ${present.length === 1 ? "is" : "are"} packaged`);
    return 1;
  }
  console.log(`inspect-installer ok: ${REQUIRED_ENTRIES.length} required entries present`);
  return 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = main(process.argv.slice(2));
}
