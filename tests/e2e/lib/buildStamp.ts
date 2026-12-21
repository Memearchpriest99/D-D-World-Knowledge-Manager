// Says whether the built app and seed tool are this worktree's. All worktrees share one CARGO_TARGET_DIR, so a newer
// exe can come from another branch, and an mtime comparison cannot tell. e2e-build.mjs records a stamp of the worktree
// path and every source file's content beside the app, with the outputs it built; npm run e2e rebuilds on any mismatch.
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

/** Files and folders the app and the seed tool are built from. A missing entry is skipped. */
function buildInputs(root: string): string[] {
  const crates = path.join(root, "crates");
  const perCrate = (existsSync(crates) ? readdirSync(crates) : []).flatMap((name) =>
    ["src", "examples", "Cargo.toml", "build.rs"].map((entry) => `crates/${name}/${entry}`),
  );
  return [
    ...perCrate,
    // The seed tool and the app include these test files with #[path].
    "crates/world-engine/tests/support",
    "crates/world-engine/tests/golden",
    "src",
    "src-tauri/src",
    "src-tauri/build.rs",
    "src-tauri/Cargo.toml",
    "src-tauri/capabilities",
    "src-tauri/icons",
    "src-tauri/tauri.conf.json",
    "data",
    "index.html",
    "vite.config.ts",
    "tsconfig.json",
    "package.json",
    "package-lock.json",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "scripts/e2e-tauri-config.json",
    "scripts/e2e-build.mjs",
  ];
}

function filesUnder(entry: string): string[] {
  if (!existsSync(entry)) return [];
  if (!statSync(entry).isDirectory()) return [entry];
  return readdirSync(entry).flatMap((name) => filesUnder(path.join(entry, name)));
}

function inputFiles(root: string): string[] {
  return buildInputs(root)
    .flatMap((entry) => filesUnder(path.join(root, entry)))
    .sort();
}

/** The hash of this worktree's path and of every build input's name and content. */
export function sourceStamp(root: string): string {
  const hash = createHash("sha256").update(path.resolve(root).toLowerCase());
  for (const file of inputFiles(root)) {
    const content = readFileSync(file);
    hash.update(`\0${path.relative(root, file).split(path.sep).join("/")}\0${content.length}\0`).update(content);
  }
  return hash.digest("hex");
}

/** The Rust sources a build touches, so cargo recompiles them from this worktree: it compares mtimes, and another
 * worktree's newer artifacts in the shared target folder would otherwise count as fresh. */
export function rustSources(root: string): string[] {
  return inputFiles(root).filter((file) => file.endsWith(".rs"));
}

function outputState(output: string): string | null {
  if (!existsSync(output)) return null;
  const stat = statSync(output);
  return `${stat.size}:${stat.mtimeMs}`;
}

export function recordBuild(stampFile: string, source: string, outputs: string[]): void {
  writeFileSync(stampFile, JSON.stringify({ source, outputs: outputs.map(outputState) }) + "\n");
}

/** True when the stamp records these sources and the outputs are still the ones that build wrote. */
export function isCurrentBuild(stampFile: string, source: string, outputs: string[]): boolean {
  const states = outputs.map(outputState);
  if (!existsSync(stampFile) || states.includes(null)) return false;
  return readFileSync(stampFile, "utf8") === JSON.stringify({ source, outputs: states }) + "\n";
}
