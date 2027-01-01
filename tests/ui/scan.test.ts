// Pins the mechanical UI rules: no colour literals outside tokens.css, writes via mutate(), switches as checkboxes, and the tracked Markdown allow-list.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const srcDir = join(root, "src");

function filesUnder(dir: string, extensions: string[]): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return filesUnder(path, extensions);
    return extensions.some((ext) => name.endsWith(ext)) ? [path] : [];
  });
}

const rel = (path: string) => relative(root, path).split(sep).join("/");
const lineOf = (text: string, index: number) => text.slice(0, index).split("\n").length;

/** Colour literals in one file: hex colours, rgb(), rgba(), hsl() and hsla(). */
function colourViolations(file: string, text: string): string[] {
  const colour = /#[0-9a-fA-F]{3,8}\b|\b(?:rgb|rgba|hsl|hsla)\s*\(/gi;
  return [...text.matchAll(colour)].map(
    (m) => `${file}:${lineOf(text, m.index ?? 0)}: colour literal ${m[0]}`,
  );
}

/** Calls to invoke() in one file that name a writing command, or do not name a literal command. */
function invokeViolations(file: string, text: string, writes: Set<string>): string[] {
  // `invoke` followed by an optional generic and an opening parenthesis.
  const call = /\binvoke\b\s*(?:<[^()]*>)?\s*\(\s*/g;
  const violations: string[] = [];
  for (const m of text.matchAll(call)) {
    const where = `${file}:${lineOf(text, m.index ?? 0)}`;
    const literal = /^(["'`])(\w+)\1/.exec(text.slice((m.index ?? 0) + m[0].length));
    if (!literal) {
      violations.push(`${where}: invoke( does not name its command with a string literal, so the write check cannot read it`);
    } else if (writes.has(literal[2])) {
      violations.push(`${where}: invoke("${literal[2]}") writes World data; send it through mutate() in src/WorldRevision.tsx`);
    }
  }
  return violations;
}

// The writing commands: every Writes row of the undo harness table, plus Tauri-only wrappers that write.
// Both are read from the Rust sources, so a new writing command is covered without editing this file.
function writingCommands(): Set<string> {
  const revision = readFileSync(join(root, "crates/world-engine/tests/revision.rs"), "utf8");
  const scan = readFileSync(join(root, "crates/world-engine/tests/scan.rs"), "utf8");
  const writes = new Set([...revision.matchAll(/name:\s*"(\w+)",\s*kind:\s*Writes\b/g)].map((m) => m[1]));
  const tauriOnly = /TAURI_ONLY_WRITES:\s*\[&str;\s*\d+\]\s*=\s*\[([^\]]*)\]/.exec(scan);
  assert.ok(tauriOnly, "TAURI_ONLY_WRITES should be readable in tests/scan.rs");
  for (const m of tauriOnly[1].matchAll(/"(\w+)"/g)) writes.add(m[1]);
  assert.ok(writes.size >= 20, `only ${writes.size} writing commands were found; the parse has drifted`);
  return writes;
}

/** The index just past the `>` that closes the JSX tag opened at `start`. A `>` inside {} (an arrow function) does not close it. */
function openingTagEnd(text: string, start: number): number {
  let depth = 0;
  for (let i = start; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}") depth--;
    else if (text[i] === ">" && depth === 0) return i + 1;
  }
  return text.length;
}

/** Elements with role="switch" in one file that are not an <input type="checkbox">. */
function switchViolations(file: string, text: string): string[] {
  const tags = [...text.matchAll(/<([A-Za-z][\w.]*)(?=\s)/g)].map((m) => ({
    name: m[1],
    start: m.index,
    end: openingTagEnd(text, m.index),
  }));
  return [...text.matchAll(/\brole=\{?\s*["'`]switch["'`]/g)].flatMap((m) => {
    // The innermost tag around the role: the last one opened before it that is still open there.
    const tag = tags.filter((t) => t.start < m.index && m.index < t.end).at(-1);
    const source = tag ? text.slice(tag.start, tag.end) : "";
    if (tag?.name === "input" && /\btype=\{?\s*["'`]checkbox["'`]/.test(source)) return [];
    return [`${file}:${lineOf(text, m.index)}: role="switch" on <${tag?.name ?? "unknown"}>`];
  });
}

/** Markdown files tracked by git that are not on the allow-list. */
function unlistedMarkdown(tracked: string[]): string[] {
  const allowed = [/^README\.md$/, /^CLAUDE\.md$/, /^GLOSSARY\.md$/, /^CODING_STANDARDS\.md$/, /^docs\/.+\.md$/];
  return tracked.filter((path) => path.endsWith(".md") && !allowed.some((pattern) => pattern.test(path)));
}

test("no colour literals in src outside src/tokens.css, and styles use var(--token)", () => {
  const violations = filesUnder(srcDir, [".ts", ".tsx", ".css"])
    .filter((file) => rel(file) !== "src/tokens.css")
    .flatMap((file) => colourViolations(rel(file), readFileSync(file, "utf8")));
  assert.deepEqual(
    violations,
    [],
    "rule: colours come from src/tokens.css, read in CSS as var(--token) and in TypeScript through the token readers. Violations:\n" +
      violations.join("\n"),
  );
});

test("the colour scan flags planted literals and accepts token references", () => {
  assert.equal(colourViolations("a.ts", "const c = '#fff';").length, 1);
  assert.equal(colourViolations("a.css", "p { color: rgb(0, 0, 0); }").length, 1);
  assert.equal(colourViolations("a.css", "p { color: hsl(10 20% 30%); }").length, 1);
  assert.deepEqual(colourViolations("a.css", "p { color: var(--content); }"), []);
});

test("UI writes go through mutate(): writing commands are invoked only from src/WorldRevision.tsx", () => {
  const writes = writingCommands();
  const violations = filesUnder(srcDir, [".ts", ".tsx"])
    .filter((file) => rel(file) !== "src/WorldRevision.tsx")
    .flatMap((file) => invokeViolations(rel(file), readFileSync(file, "utf8"), writes));
  assert.deepEqual(
    violations,
    [],
    "rule: every World write goes through mutate() so the revision moves and undo is recorded. Violations:\n" +
      violations.join("\n"),
  );
});

test("the invoke scan flags a planted write and an unreadable command name, and accepts reads", () => {
  const writes = new Set(["create_node"]);
  assert.equal(invokeViolations("a.tsx", 'await invoke("create_node", { title });', writes).length, 1);
  assert.equal(invokeViolations("a.tsx", "await invoke<T>(name, {});", writes).length, 1);
  assert.deepEqual(invokeViolations("a.tsx", 'await invoke<Node[]>("list_nodes", {});', writes), []);
  assert.deepEqual(invokeViolations("a.ts", 'import { invoke } from "@tauri-apps/api/core";', writes), []);
});

test("every role=\"switch\" in src is an <input type=\"checkbox\">, so its state shows on screen", () => {
  const violations = filesUnder(srcDir, [".tsx"]).flatMap((file) => switchViolations(rel(file), readFileSync(file, "utf8")));
  assert.deepEqual(
    violations,
    [],
    'rule: a switch is an <input type="checkbox" role="switch">; a button with aria-checked looks the same on and off. Violations:\n' +
      violations.join("\n"),
  );
});

test("the switch scan flags a planted button and a wrong input, and accepts a checkbox", () => {
  const button = '<label>\n  <button type="button" onClick={() => set(!on)} role="switch" aria-checked={on}>\n';
  assert.deepEqual(switchViolations("a.tsx", button), ['a.tsx:2: role="switch" on <button>']);
  assert.equal(switchViolations("a.tsx", '<input type="text" role="switch" />').length, 1);
  assert.equal(switchViolations("a.tsx", '<input type="checkbox" /><div role={"switch"}></div>').length, 1);
  assert.deepEqual(switchViolations("a.tsx", '<input onChange={(e) => set(e)} role="switch" checked={on} type="checkbox" />'), []);
  assert.deepEqual(switchViolations("a.tsx", '<button type="button" aria-pressed={on}>'), []);
});

test("only the allow-listed Markdown files are tracked by git", () => {
  const tracked = execFileSync("git", ["ls-files"], { cwd: root, encoding: "utf8" }).split("\n");
  const unlisted = unlistedMarkdown(tracked);
  assert.deepEqual(
    unlisted,
    [],
    "rule: Markdown is tracked only for README.md, CLAUDE.md, GLOSSARY.md, CODING_STANDARDS.md and docs/. Unlisted: " +
      unlisted.join(", "),
  );
});

test("the Markdown scan flags an unlisted file and accepts the allow-list", () => {
  assert.deepEqual(unlistedMarkdown(["docs/adr/0001-x.md", "README.md"]), []);
  assert.deepEqual(unlistedMarkdown(["notes/plan.md"]), ["notes/plan.md"]);
});

// Fonts (ticket 09): only the open set ships. A trial or personal-use face must never reach src/ or the font folder,
// by file name or inside the font file (its name table, in either byte order).
const FORBIDDEN_FONT = /modesto|pangea|fwtrial/i;
const fontDir = join(srcDir, "assets", "fonts");

function everyFileUnder(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? everyFileUnder(path) : [path];
  });
}

/** Forbidden font names in one file: its path, or its bytes read as Latin-1 or UTF-16LE. */
function forbiddenFontViolations(file: string, bytes: Buffer): string[] {
  const hits: string[] = [];
  if (FORBIDDEN_FONT.test(file)) hits.push(`${file}: file name`);
  if (FORBIDDEN_FONT.test(bytes.toString("latin1")) || FORBIDDEN_FONT.test(bytes.toString("utf16le"))) {
    hits.push(`${file}: contents`);
  }
  return hits;
}

test("no trial or personal-use font name appears in src/ or in the font folder", () => {
  const violations = everyFileUnder(srcDir).flatMap((file) =>
    forbiddenFontViolations(rel(file), readFileSync(file)),
  );
  assert.deepEqual(
    violations,
    [],
    "rule: only the open font set (Nodesto Caps Condensed, Alegreya) ships; Modesto Condensed and Pangea Text are personal-use or trial licences. Violations:\n" +
      violations.join("\n"),
  );
});

test("the open font files are bundled in src/assets/fonts/open", () => {
  const open = join(fontDir, "open");
  assert.ok(existsSync(open), "src/assets/fonts/open must exist");
  for (const name of ["NodestoCapsCondensed-Bold.ttf", "Alegreya-Regular.ttf", "Alegreya-Bold.ttf"]) {
    assert.ok(existsSync(join(open, name)), `${name} must be bundled locally`);
  }
});

test("the font scan flags a planted trial name in a file or a font and accepts the open set", () => {
  assert.equal(forbiddenFontViolations("src/assets/fonts/Modesto.ttf", Buffer.from("")).length, 1);
  assert.equal(forbiddenFontViolations("src/a.ts", Buffer.from("font: 'Pangea Text'")).length, 1);
  assert.equal(forbiddenFontViolations("src/b.ttf", Buffer.from("M\0o\0d\0e\0s\0t\0o\0", "latin1")).length, 1);
  assert.equal(forbiddenFontViolations("src/c.ttf", Buffer.from("Alegreya Regular")).length, 0);
  assert.deepEqual(forbiddenFontViolations("src/fonts.css", Buffer.from("font-family: 'Alegreya';")), []);
});

// Licence notices (ticket 09): the notice for each bundled font ships in docs/ with the app's other notices.
test("the font licence notices ship with the app", () => {
  const notices = readFileSync(join(root, "docs/third-party-fonts.md"), "utf8");
  assert.match(notices, /Nodesto Caps Condensed[\s\S]*CC BY-SA 4\.0/);
  assert.match(notices, /Alegreya[\s\S]*SIL OPEN FONT LICENSE Version 1\.1/);
  assert.match(readFileSync(join(root, "README.md"), "utf8"), /third-party-fonts\.md/);
});

// The words of ADR 0034's amendment of 2026-12-30: the DM reads "Secret", and a Node has a level, so no Node is "a secret
// Node". The comments of src/ use the same words. `dmSecret` and `secretNodes` are names in the code, not words, and pass.
// The text that vectors and prompts are made from is in the Rust crates and keeps "DM Secrets".
function retiredWords(file: string, text: string): string[] {
  return [...text.matchAll(/\bDM\s+Secrets?\b|\bsecret\s+Nodes?\b/gi)].map(
    (m) => `${file}:${lineOf(text, m.index ?? 0)}: ${m[0].replace(/\s+/g, " ")}`,
  );
}

test("src/ says Secret and names a level, never DM Secret or secret Node", () => {
  const files = filesUnder(srcDir, [".ts", ".tsx", ".css"]);
  assert.deepEqual(files.flatMap((file) => retiredWords(rel(file), readFileSync(file, "utf8"))), []);
});

test("the word scan flags the retired words and accepts names in the code", () => {
  assert.deepEqual(retiredWords("a.tsx", "ok\n<summary>DM Secrets</summary>"), ["a.tsx:2: DM Secrets"]);
  assert.deepEqual(retiredWords("a.ts", "// A secret\n// Node\nconst x = `a Secret Node`;"), ["a.ts:3: Secret Node"]);
  assert.deepEqual(retiredWords("a.ts", 'draft.dmSecret; import "./secretNodes"; "has secrets"; "Secret Era"'), []);
});

// What Known by replaced (known-by ticket 12). Each of these could store or read who knows a fact without its level, so
// none may come back. `secret_texts` is also the name of a local variable, so only the function is looked for.
const RETIRED_OPERATION =
  /\b(?:accept_session_edge|set_edge_audiences|edge_audiences_of_node|EdgeAudiences|update_node|NodeContent|SecretContent|legacy_known_by|node_known_by_count|knownByLossText|fn secret_texts)\b/g;

function retiredOperations(file: string, text: string): string[] {
  return [...text.matchAll(RETIRED_OPERATION)].map((m) => `${file}:${lineOf(text, m.index ?? 0)}: ${m[0]}`);
}

test("no operation that Known by replaced is left in the engine, the shell or the UI", () => {
  const crates = readdirSync(join(root, "crates")).flatMap((name) => [join("crates", name, "src"), join("crates", name, "examples")]);
  const files = [...crates, "src-tauri/src", "src"]
    .map((dir) => join(root, dir))
    .filter(existsSync)
    .flatMap((dir) => filesUnder(dir, [".rs", ".ts", ".tsx"]));
  assert.ok(files.length > 100, `only ${files.length} source files were found`);
  assert.deepEqual(files.flatMap((file) => retiredOperations(rel(file), readFileSync(file, "utf8"))), []);
});

test("the operation scan flags a retired name and accepts the ones that took over", () => {
  assert.deepEqual(retiredOperations("a.rs", "x\npub fn accept_session_edge("), ["a.rs:2: accept_session_edge"]);
  assert.deepEqual(retiredOperations("a.rs", "accept_session_edge_known_by(); let secret_texts = 1; CardContent"), []);
});
