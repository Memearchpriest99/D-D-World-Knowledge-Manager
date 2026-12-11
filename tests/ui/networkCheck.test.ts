import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { checkNetwork, findForbiddenSourceCalls, findNetworkCrates } from "../../scripts/lib/network.mjs";

function fixture(files: Record<string, string>): string {
  const root = mkdtempSync(path.join(tmpdir(), "net-check-"));
  for (const [rel, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    writeFileSync(path.join(root, rel), text);
  }
  return root;
}

const CLEAN = {
  "src/App.tsx": "export const x = invoke('hello');\n",
  "crates/model-delivery/Cargo.toml": '[dependencies]\nreqwest = { version = "0.13" }\n',
  "crates/engine/Cargo.toml": '[dependencies]\nserde = "1"\n',
};

test("a clean tree passes", () => {
  const root = fixture(CLEAN);
  try {
    assert.deepEqual(checkNetwork(root), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

for (const call of ["fetch(url)", "new XMLHttpRequest()", "new WebSocket(u)", "new EventSource(u)"]) {
  test(`${call} in src/ fails`, () => {
    const root = fixture({ ...CLEAN, "src/bad.ts": `const a = ${call};\n` });
    try {
      const problems = checkNetwork(root);
      assert.equal(problems.length, 1);
      assert.match(problems[0], /src[\\/]bad\.ts/);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
}

test("a method named prefetch( is not fetch(", () => {
  assert.deepEqual(findForbiddenSourceCalls("prefetch(x); obj.refetch(y);"), []);
  assert.equal(findForbiddenSourceCalls("window.fetch(x)").length, 1);
});

test("a network crate outside the allow-list fails", () => {
  for (const dep of ['reqwest = "0.13"', 'ureq = "2"', 'hyper = "1"', 'tokio = { version = "1", features = ["net"] }', "[dependencies.reqwest]\nversion = \"0.13\""]) {
    const root = fixture({ ...CLEAN, "crates/inference/Cargo.toml": `[dependencies]\n${dep}\n` });
    try {
      const problems = checkNetwork(root);
      assert.equal(problems.length, 1, dep);
      assert.match(problems[0], /inference/);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
});

test("tokio without a net feature is fine, and model-delivery is allowed", () => {
  assert.deepEqual(findNetworkCrates('[dependencies]\ntokio = { version = "1", features = ["rt"] }\n'), []);
  assert.deepEqual(findNetworkCrates('[dependencies]\nreqwest = "1"\n').length, 1);
});
