// Fails when the npm @tauri-apps packages and the Rust tauri crates are on different minor lines.
// Plain Node, no dependencies. Run with: npm run check:versions
import { readFileSync } from "node:fs";
import {
  checkTauriVersions,
  parseCargoLockVersions,
  parsePackageLockVersions,
} from "./lib/versions.mjs";

const npm = parsePackageLockVersions(
  JSON.parse(readFileSync(new URL("../package-lock.json", import.meta.url), "utf8")),
);
const crates = parseCargoLockVersions(
  readFileSync(new URL("../Cargo.lock", import.meta.url), "utf8"),
);

const problems = checkTauriVersions({ npm, crates });
if (problems.length > 0) {
  console.error("Tauri versions are not aligned:");
  for (const p of problems) console.error(`  - ${p}`);
  console.error("Bump the npm packages in package.json or the tauri crates in Cargo.toml so the minor lines match.");
  process.exit(1);
}
const tauriCrate = crates.get("tauri")?.[0];
console.log(`check:versions ok: @tauri-apps/api ${npm.get("@tauri-apps/api")} and @tauri-apps/cli ${npm.get("@tauri-apps/cli")} match tauri ${tauriCrate}`);
