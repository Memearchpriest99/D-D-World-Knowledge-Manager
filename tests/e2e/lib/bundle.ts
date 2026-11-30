// Pure helpers for the failure bundle (npm run e2e:bundle) and for the snapshot folders the harness writes.
import { createHash } from "node:crypto";

export const FILE_NOTES: Record<string, string> = {
  "full-page.png": "the whole window when the test failed",
  "canvas.png": "the graph or tree area when the test failed",
  "page.html": "the page's HTML when the test failed",
  "console.txt": "console messages and uncaught page errors",
  "app.log": "the app's stdout and stderr for this run",
  "geometry.json": "canvas boxes from window.__e2e (graph and tree), zoom and pan",
  "trace.zip": "Playwright trace: npx playwright show-trace <file>",
  "failure.json": "test title, source file, assertion messages and the World it ran on",
  "snapshot-errors.txt": "a snapshot step that could not run, and why",
};

export interface FailureRecord {
  title: string;
  /** Full title path, suites included, for reading. */
  path: string;
  /** Test file relative to the repo root, with the line. */
  file: string;
  /** The component the test drives, from its source annotation. */
  source: string | null;
  messages: string[];
  slug: string;
  scenario: string;
  /** The files the snapshot folder holds. */
  files: string[];
}

/** A folder name for a run: the start of the slug plus a hash, so titles that share a start stay apart. */
export function runFolderFor(titlePath: string): string {
  const hash = createHash("sha1").update(titlePath).digest("hex").slice(0, 8);
  return `${slugFor(titlePath).slice(0, 40).replace(/-+$/, "")}-${hash}`;
}

/** A folder name from a test title: lower case, letters and digits, dashes, at most 80 characters. */
export function slugFor(title: string): string {
  const slug = title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80)
    .replace(/-+$/, "");
  return slug === "" ? "untitled" : slug;
}

/** Escapes a title for Playwright's --grep, which reads it as a regular expression. */
export function escapeForGrep(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function rerunCommand(title: string): string {
  const quoted = escapeForGrep(title).replace(/"/g, '\\"');
  return `npm run e2e -- -g "${quoted}"`;
}

function indent(text: string, spaces: number): string {
  const pad = " ".repeat(spaces);
  return text
    .split("\n")
    .map((line) => (line === "" ? "" : pad + line))
    .join("\n");
}

export function buildReport(input: { generatedAt: string; failures: FailureRecord[] }): string {
  const lines: string[] = [
    "E2E failure bundle",
    `Generated: ${input.generatedAt}`,
    `Failing tests: ${input.failures.length}`,
    "",
  ];
  if (input.failures.length === 0) {
    lines.push("No failing tests. Nothing to fix.");
    return lines.join("\n") + "\n";
  }
  lines.push(
    "Read this file first. Each failing test has a folder next to it, named by its Snapshot line.",
    "",
  );
  input.failures.forEach((f, i) => {
    lines.push(`${i + 1}. ${f.title}`);
    lines.push(`   Test path: ${f.path}`);
    lines.push(`   File: ${f.file}`);
    lines.push(`   Source: ${f.source ?? "not annotated; find the component the test drives"}`);
    lines.push("   Assertion:");
    lines.push(indent(f.messages.length > 0 ? f.messages.join("\n") : "(no message)", 5));
    lines.push(`   Snapshot: ${f.slug}/ (World: ${f.scenario})`);
    for (const name of f.files) {
      lines.push(`     ${name}: ${FILE_NOTES[name] ?? ""}`.trimEnd());
    }
    lines.push(`   Rerun only this test: ${rerunCommand(f.title)}`);
    lines.push("");
  });
  lines.push("Files in each snapshot folder:");
  for (const [name, note] of Object.entries(FILE_NOTES)) {
    lines.push(`  ${name}  ${note}`);
  }
  lines.push("");
  lines.push("Next: view the PNGs with the Read tool, locate the Source, and follow docs/agents/ui-failures.md.");
  return lines.join("\n") + "\n";
}
