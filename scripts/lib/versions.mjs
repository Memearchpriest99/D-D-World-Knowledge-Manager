// Pure helpers for checking that the npm @tauri-apps packages and the Rust tauri crates share a
// minor line. No file IO here: scripts/check-tauri-versions.mjs reads the lock files and calls these.

// Pairs of [npm package, Rust crate] that must share a major.minor line.
// The plugin pair is optional: it is checked only when both lock files contain it.
const REQUIRED_PAIRS = [
  ["@tauri-apps/api", "tauri"],
  ["@tauri-apps/cli", "tauri"],
];
const OPTIONAL_PAIRS = [["@tauri-apps/plugin-dialog", "tauri-plugin-dialog"]];

/**
 * "2.12.5" -> "2.12"; a range prefix such as "^" or "~" is ignored. Returns null if no major.minor.
 * @param {string} version
 * @returns {string | null}
 */
export function minorOf(version) {
  const m = /^[\s^~>=<v]*(\d+)\.(\d+)/.exec(version);
  return m ? `${m[1]}.${m[2]}` : null;
}

/**
 * Name -> list of versions, from the [[package]] blocks of a Cargo.lock.
 * @param {string} text
 * @returns {Map<string, string[]>}
 */
export function parseCargoLockVersions(text) {
  const versions = new Map();
  for (const block of text.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const name = /^name = "([^"]+)"/m.exec(block);
    const version = /^version = "([^"]+)"/m.exec(block);
    if (!name || !version) continue;
    if (!versions.has(name[1])) versions.set(name[1], []);
    versions.get(name[1]).push(version[1]);
  }
  return versions;
}

/**
 * Top-level package name -> installed version, from a parsed package-lock.json (lockfile v2/v3).
 * @param {{ packages?: Record<string, { name?: string, version?: string }> }} lock
 * @returns {Map<string, string>}
 */
export function parsePackageLockVersions(lock) {
  const versions = new Map();
  for (const [key, entry] of Object.entries(lock.packages ?? {})) {
    const m = /^node_modules\/((?:@[^/]+\/)?[^/]+)$/.exec(key);
    if (m && entry.version && !versions.has(m[1])) versions.set(m[1], entry.version);
  }
  return versions;
}

/**
 * Compares the packages in the lock-file maps. Returns a list of problem strings; empty when aligned.
 * npm: Map of npm package -> version. crates: Map of crate -> list of versions.
 * @param {{ npm: Map<string, string>, crates: Map<string, string[]> }} versions
 * @returns {string[]}
 */
export function checkTauriVersions({ npm, crates }) {
  const problems = [];
  const reportedDuplicates = new Set();
  const pairs = [
    ...REQUIRED_PAIRS.map((p) => ({ pair: p, required: true })),
    ...OPTIONAL_PAIRS.map((p) => ({ pair: p, required: false })),
  ];
  for (const { pair: [pkg, crate], required } of pairs) {
    const npmVersion = npm.get(pkg);
    const crateVersions = crates.get(crate) ?? [];
    if (npmVersion === undefined) {
      if (required) problems.push(`npm package ${pkg} is missing from package-lock.json`);
      continue;
    }
    if (crateVersions.length === 0) {
      if (required) problems.push(`crate ${crate} is missing from Cargo.lock`);
      continue;
    }
    if (crateVersions.length > 1) {
      if (!reportedDuplicates.has(crate)) {
        reportedDuplicates.add(crate);
        problems.push(`crate ${crate} appears at ${crateVersions.length} versions in Cargo.lock (${crateVersions.join(", ")})`);
      }
      continue;
    }
    const crateVersion = crateVersions[0];
    const npmMinor = minorOf(npmVersion);
    const crateMinor = minorOf(crateVersion);
    if (npmMinor !== crateMinor) {
      problems.push(
        `${pkg} ${npmVersion} (npm) does not match ${crate} ${crateVersion} (crate): minor lines ${npmMinor} and ${crateMinor}`,
      );
    }
  }
  return problems;
}
