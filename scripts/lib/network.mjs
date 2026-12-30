// Pure helpers for the network allow-list check (ADR 0006). Plain Node, no dependencies.
import { readdirSync, readFileSync, statSync, existsSync } from "node:fs";
import path from "node:path";

/** Crates allowed to declare a network client. */
export const NETWORK_ALLOW_LIST = ["model-delivery"];

const NETWORK_CRATES = [
  "reqwest", "ureq", "hyper", "hyper-util", "isahc", "surf", "attohttpc", "curl", "awc", "actix-web",
  "tungstenite", "tokio-tungstenite", "websocket", "async-std-surf", "minreq", "http-client", "tiny_http",
];
const TOKIO_NET_FEATURES = ["net", "full"];

const FORBIDDEN_SOURCE = /(?<![\w$])(fetch\s*\(|XMLHttpRequest\b|WebSocket\b|EventSource\b)/g;

/**
 * Forbidden browser network calls in one source text, as the matched snippets.
 * @param {string} text
 * @returns {string[]}
 */
export function findForbiddenSourceCalls(text) {
  return [...text.matchAll(FORBIDDEN_SOURCE)].map((m) => m[1]);
}

/**
 * Network client dependencies declared in one Cargo.toml text.
 * @param {string} toml
 * @returns {string[]}
 */
export function findNetworkCrates(toml) {
  const found = [];
  const lines = toml.split(/\r?\n/);
  let section = "";
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].replace(/#.*$/, "").trim();
    const header = line.match(/^\[(.+)\]$/);
    if (header) {
      section = header[1];
      const dotted = section.match(/dependencies\.(.+)$/);
      if (dotted) {
        const name = dotted[1].replace(/["']/g, "");
        let body = "";
        for (let j = i + 1; j < lines.length && !lines[j].trim().startsWith("["); j++) body += lines[j] + "\n";
        if (isNetwork(name, body)) found.push(name);
      }
      continue;
    }
    if (!/dependencies$/.test(section)) continue;
    const dep = line.match(/^([A-Za-z0-9_-]+)\s*=\s*(.*)$/);
    if (!dep) continue;
    let value = dep[2];
    // A value that opens a table or array without closing it continues on later lines.
    let j = i;
    while (/[{\[]/.test(value) && !balanced(value) && j + 1 < lines.length) value += " " + lines[++j];
    if (isNetwork(dep[1], value)) found.push(dep[1]);
  }
  return found;
}

function balanced(text) {
  const count = (re) => (text.match(re) ?? []).length;
  return count(/\{/g) === count(/\}/g) && count(/\[/g) === count(/\]/g);
}

function isNetwork(name, body) {
  if (NETWORK_CRATES.includes(name)) return true;
  if (name === "tokio") return TOKIO_NET_FEATURES.some((f) => new RegExp(`["']${f}["']`).test(body));
  return false;
}

function* walk(dir, skip) {
  for (const entry of readdirSync(dir)) {
    if (skip.includes(entry)) continue;
    const full = path.join(dir, entry);
    if (statSync(full).isDirectory()) yield* walk(full, skip);
    else yield full;
  }
}

/**
 * Problems found under `root`: forbidden calls in src/ and network crates outside the allow-list.
 * @param {string} root
 * @returns {string[]}
 */
export function checkNetwork(root) {
  const problems = [];
  const src = path.join(root, "src");
  if (existsSync(src)) {
    for (const file of walk(src, ["node_modules"])) {
      if (!/\.(tsx?|jsx?|mjs|html)$/.test(file)) continue;
      const hits = findForbiddenSourceCalls(readFileSync(file, "utf8"));
      for (const hit of new Set(hits)) {
        problems.push(`${path.relative(root, file)}: uses ${hit.replace(/\s*\($/, "(")} (the webview must not touch the network)`);
      }
    }
  }
  const manifests = [];
  const rootToml = path.join(root, "Cargo.toml");
  if (existsSync(rootToml)) manifests.push(rootToml);
  for (const group of ["crates", "src-tauri"]) {
    const dir = path.join(root, group);
    if (!existsSync(dir)) continue;
    if (existsSync(path.join(dir, "Cargo.toml"))) manifests.push(path.join(dir, "Cargo.toml"));
    for (const entry of readdirSync(dir)) {
      const toml = path.join(dir, entry, "Cargo.toml");
      if (existsSync(toml)) manifests.push(toml);
    }
  }
  for (const manifest of manifests) {
    const crate = path.basename(path.dirname(manifest));
    if (NETWORK_ALLOW_LIST.includes(crate)) continue;
    for (const dep of findNetworkCrates(readFileSync(manifest, "utf8"))) {
      problems.push(`${path.relative(root, manifest)}: declares network client "${dep}"; only ${NETWORK_ALLOW_LIST.join(", ")} may`);
    }
  }
  return problems;
}
