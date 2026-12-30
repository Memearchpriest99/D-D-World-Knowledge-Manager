#!/usr/bin/env node
// Model spike (ticket 02): a local, opt-in evaluation of the candidate models on this machine.
// It starts llama-server for each model, measures footprints from the server log, and runs the
// eval fixture in eval-set.json against the Khazan test World (read only).
// Runs only when DM_MODEL_SPIKE=1. Never part of scripts/check.sh or CI.
//
// Usage: DM_MODEL_SPIKE=1 node scripts/model-spike/run.mjs [--backend vulkan|cuda] [--device Vulkan1|CUDA0] [--gen id,id] [--emb id,id]
//          [--khazan <Khazan.world.bak>] [--bin <llama bin dir>] [--models <gguf dir>] [--out <results.json>]
//          [--speed] [--speed-runs 5]
// --backend picks the default device (vulkan: Vulkan1, cuda: CUDA0). --speed adds llama-bench prompt and
// generation tokens per second (512 and 128 tokens, median of --speed-runs repetitions) and the median time of
// one embedding batch (the public text of every Khazan and synthetic node in one request).

import { DatabaseSync } from "node:sqlite";
import { spawn, execFileSync } from "node:child_process";
import { openSync, readFileSync, writeFileSync, mkdirSync, createReadStream, statSync } from "node:fs";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

if (process.env.DM_MODEL_SPIKE !== "1") {
  console.error("model-spike is opt-in: set DM_MODEL_SPIKE=1. It loads models onto the GPU and is never run in CI.");
  process.exit(2);
}

const here = dirname(fileURLToPath(import.meta.url));
const eval_ = JSON.parse(readFileSync(join(here, "eval-set.json"), "utf8"));
const AI = join(homedir(), "dm-world-ai").replaceAll("\\", "/");
const DEFAULTS = {
  bin: AI + "/bin/llama-b12900-win-vulkan-x64",
  models: AI + "/models",
  out: AI + "/spike/results.json",
  khazan: (process.env.APPDATA ?? "") + "/app.dmworld.knowledgegraph/worlds/Khazan.world.bak",
  backend: "vulkan",
  device: null,
  speed: false,
  speedRuns: 5,
  ctx: 8192,
  embCtx: 512,
  gen: [
    { id: "qwen3.5-0.8b-q4_k_m", file: "Qwen_Qwen3.5-0.8B-Q4_K_M.gguf", source: "bartowski/Qwen_Qwen3.5-0.8B-GGUF" },
    { id: "qwen3.5-2b-q4_k_m", file: "Qwen_Qwen3.5-2B-Q4_K_M.gguf", source: "bartowski/Qwen_Qwen3.5-2B-GGUF" },
    { id: "qwen3.5-4b-q4_k_m", file: "Qwen_Qwen3.5-4B-Q4_K_M.gguf", source: "bartowski/Qwen_Qwen3.5-4B-GGUF" },
  ],
  emb: [
    { id: "qwen3-embedding-0.6b-f16", file: "Qwen3-Embedding-0.6B-f16.gguf", source: "Qwen/Qwen3-Embedding-0.6B-GGUF" },
    { id: "qwen3-embedding-0.6b-q8_0", file: "Qwen3-Embedding-0.6B-Q8_0.gguf", source: "Qwen/Qwen3-Embedding-0.6B-GGUF" },
    { id: "qwen3-embedding-0.6b-q5_k_m", file: "Qwen3-Embedding-0.6B-Q5_K_M.gguf", source: "requantised locally from Qwen/Qwen3-Embedding-0.6B-GGUF f16" },
  ],
};

function parseArgs(argv) {
  const o = { ...DEFAULTS };
  for (let i = 0; i < argv.length; i++) {
    const k = argv[i], v = argv[i + 1];
    if (k === "--device") o.device = v, i++;
    else if (k === "--backend") o.backend = v, i++;
    else if (k === "--speed") o.speed = true;
    else if (k === "--speed-runs") o.speedRuns = Number(v), i++;
    else if (k === "--khazan") o.khazan = v, i++;
    else if (k === "--bin") o.bin = v, i++;
    else if (k === "--models") o.models = v, i++;
    else if (k === "--out") o.out = v, i++;
    else if (k === "--ctx") o.ctx = Number(v), i++;
    else if (k === "--embctx") o.embCtx = Number(v), i++;
    else if (k === "--gen") o.genOnly = v.split(","), i++;
    else if (k === "--emb") o.embOnly = v.split(","), i++;
    else throw new Error("unknown argument " + k);
  }
  if (!["vulkan", "cuda"].includes(o.backend)) throw new Error("--backend must be vulkan or cuda");
  if (!o.device) o.device = o.backend === "cuda" ? "CUDA0" : "Vulkan1";
  if (o.genOnly) o.gen = o.gen.filter((m) => o.genOnly.includes(m.id));
  if (o.embOnly) o.emb = o.emb.filter((m) => o.embOnly.includes(m.id));
  return o;
}

const args = parseArgs(process.argv.slice(2));
const LLAMA = args.bin + "/llama-server.exe";
const LOG_DIR = dirname(args.out) + "/logs";
mkdirSync(LOG_DIR, { recursive: true });
mkdirSync(dirname(args.out), { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- Khazan (read only) ----------------------------------------------------------------------
function readKhazan(path) {
  const db = new DatabaseSync(path, { readOnly: true });
  try {
    const nodes = db.prepare("select id, title, hook, traits from nodes order by id").all().map((n) => ({
      key: "k:" + n.id,
      title: n.title,
      labels: db.prepare("select l.name from node_labels nl join labels l on l.id = nl.label_id where nl.node_id = ?").all(n.id).map((r) => r.name),
      hook: n.hook,
      traits: JSON.parse(n.traits || "[]"),
    }));
    const edges = db.prepare(
      "select e.source, e.target, e.predicate, s.title st, t.title tt from edges e join nodes s on s.id = e.source join nodes t on t.id = e.target",
    ).all().map((e) => ({ src: "k:" + e.source, tgt: "k:" + e.target, predicate: e.predicate, st: e.st, tt: e.tt }));
    return { nodes, edges };
  } finally {
    db.close();
  }
}

// Public text only (ADR 0012): title, labels, hook, traits. Secrets are never embedded here.
function publicText(n) {
  const parts = [n.title + ".", "Labels: " + (n.labels.join(", ") || "none") + "."];
  if (n.hook) parts.push(n.hook);
  if (n.traits.length) parts.push("Traits: " + n.traits.join(", ") + ".");
  return parts.join(" ");
}

// ---- helpers ---------------------------------------------------------------------------------
async function sha256(path) {
  const h = createHash("sha256");
  for await (const chunk of createReadStream(path)) h.update(chunk);
  return h.digest("hex");
}

function gpuUsedMiB() {
  return Number(execFileSync("nvidia-smi", ["--query-gpu=memory.used", "--format=csv,noheader,nounits"], { encoding: "utf8" }).trim().split("\n")[0]);
}

function startServer({ model, port, extra, log, device }) {
  const fd = openSync(log, "w");
  const child = spawn(LLAMA, ["-m", model, "--host", "127.0.0.1", "--port", String(port), "--verbose", "--fit", "off", "--device", device, "-ngl", "99", ...extra], {
    stdio: ["ignore", fd, fd],
    windowsHide: true,
  });
  const state = { exited: null };
  child.on("exit", (code, signal) => { state.exited = { code, signal }; });
  return { child, port, log, state };
}

async function waitHealthy(srv, timeoutMs = 300000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    if (srv.state.exited) throw new Error("llama-server exited early " + JSON.stringify(srv.state.exited) + " (log " + srv.log + ")");
    try {
      const r = await fetch("http://127.0.0.1:" + srv.port + "/health");
      if (r.ok) return;
    } catch {}
    await sleep(500);
  }
  throw new Error("llama-server did not become healthy (log " + srv.log + ")");
}

async function stopServer(srv) {
  srv.child.kill();
  for (let i = 0; i < 60 && !srv.state.exited; i++) await sleep(250);
}

// Footprint from llama.cpp's own allocation lines: the last occurrence is the real load (earlier ones are the fit pass).
function footprint(log) {
  const text = readFileSync(log, "utf8");
  const last = (re) => { let m = null; for (const x of text.matchAll(re)) m = x; return m; };
  const MiB = (s) => Math.round(Number(s) * 1024 * 1024);
  // Device names: Vulkan0/Vulkan1 for the Vulkan build, CUDA0 for the CUDA build; host buffers are CPU_Mapped, Vulkan_Host, CUDA_Host.
  const weights = last(/load_tensors:\s+((?:Vulkan|CUDA)\d+) model buffer size =\s+([\d.]+) MiB/g);
  const host = last(/load_tensors:\s+(CPU_Mapped|Vulkan_Host|CUDA_Host) model buffer size =\s+([\d.]+) MiB/g);
  const kv = last(/llama_kv_cache: size =\s+([\d.]+) MiB/g);
  const rs = last(/llama_memory_recurrent: size =\s+([\d.]+) MiB/g);
  const compute = last(/sched_reserve:\s+((?:Vulkan|CUDA)\d+) compute buffer size =\s+([\d.]+) MiB/g);
  const breakdown = last(/- ((?:Vulkan|CUDA)\d+)[^\n]*/g);
  const licence = last(/general\.license str\s+=\s+(\S+)/g);
  const ctx = last(/llama_context: n_ctx\s+=\s+(\d+)/g);
  const g = (m, i) => (m ? MiB(m[i]) : 0);
  const weightsBytes = g(weights, 2), kvBytes = g(kv, 1), rsBytes = g(rs, 1), computeBytes = g(compute, 2);
  return {
    weightsBytes, kvBytes: kvBytes + rsBytes, computeBytes,
    gpuTotalBytes: weightsBytes + kvBytes + rsBytes + computeBytes,
    hostBytes: g(host, 2),
    licence: licence ? licence[1] : null,
    contextLength: ctx ? Number(ctx[1]) : null,
    breakdownLine: breakdown ? breakdown[0].trim() : null,
  };
}

// ---- generation eval -------------------------------------------------------------------------
async function chat(port, body) {
  const r = await fetch("http://127.0.0.1:" + port + "/v1/chat/completions", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ temperature: 0, chat_template_kwargs: { enable_thinking: false }, ...body }),
  });
  if (!r.ok) throw new Error("chat " + r.status + ": " + (await r.text()));
  return r.json();
}

const REFUSAL = "I don't have that in your world";

function contextFor(keys, khazan) {
  const byKey = new Map([...khazan.nodes, ...eval_.synthetic.map((s) => ({ key: s.id, title: s.title, labels: s.labels, hook: s.hook, traits: s.traits }))].map((n) => [n.key, n]));
  const lines = [];
  for (const k of keys) {
    const n = byKey.get(k);
    if (!n) throw new Error("eval item references unknown node " + k);
    lines.push("- " + n.title + " (" + (n.labels.join(", ") || "no label") + ")" + (n.hook ? ". " + n.hook : "") + ".");
    for (const e of khazan.edges) {
      if (e.src === k) lines.push("- " + e.st + " " + e.predicate + " " + e.tt + ".");
    }
  }
  return [...new Set(lines)].join("\n");
}

async function runGeneration(srv, khazan) {
  const items = [];
  const timings = [];
  const note = (r) => { timings.push(r.timings); return r; };
  // lore Q&A, answered only from the context the eval item supplies (the retrieval step is measured separately)
  for (const item of eval_.loreItems) {
    const r = note(await chat(srv.port, {
      max_tokens: 160,
      messages: [
        { role: "system", content: "Answer the question using only the context. If the context does not contain the answer, reply exactly: " + REFUSAL + "." },
        { role: "user", content: "Context:\n" + contextFor(item.nodes, khazan) + "\n\nQuestion: " + item.question },
      ],
    }));
    const text = r.choices[0].message.content ?? "";
    const pass = new RegExp(item.expect, "i").test(text) && (item.refusal || !new RegExp(REFUSAL.replace(/'/g, "."), "i").test(text));
    items.push({ kind: "lore", question: item.question, refusal: item.refusal, pass, answer: text.slice(0, 240) });
  }
  // predicate proposals, constrained to the predicate vocabulary
  const predSchema = { type: "object", properties: { predicate: { enum: eval_.predicateVocabulary } }, required: ["predicate"], additionalProperties: false };
  const titleOf = (k) => (khazan.nodes.find((n) => n.key === k) ?? eval_.synthetic.find((s) => s.id === k)).title;
  for (const item of eval_.predicateItems) {
    const r = note(await chat(srv.port, {
      max_tokens: 60,
      messages: [
        { role: "system", content: "You propose the predicate of a new edge in a world graph. Choose one predicate from this list: " + eval_.predicateVocabulary.join(", ") + "." },
        { role: "user", content: 'Session note: "' + item.note + '"\nSource: ' + titleOf(item.source) + "\nTarget: " + titleOf(item.target) + '\nReply as JSON {"predicate": "..."}.' },
      ],
      response_format: { type: "json_schema", json_schema: { name: "predicate", schema: predSchema } },
    }));
    let predicate = null;
    try { predicate = JSON.parse(r.choices[0].message.content).predicate; } catch {}
    items.push({ kind: "predicate", note: item.note, predicate, pass: item.accept.includes(predicate) });
  }
  // structured Node proposals, constrained to the label list
  const nodeSchema = {
    type: "object",
    properties: { title: { type: "string", minLength: 1, maxLength: 60 }, type: { enum: eval_.labels }, hook: { type: "string", maxLength: 200 } },
    required: ["title", "type", "hook"],
    additionalProperties: false,
  };
  for (const item of eval_.structuredItems) {
    const r = note(await chat(srv.port, {
      max_tokens: 200,
      messages: [
        { role: "system", content: "Propose one new lore Node from the text. Use one Label from the list: " + eval_.labels.join(", ") + "." },
        { role: "user", content: item.text },
      ],
      response_format: { type: "json_schema", json_schema: { name: "node", schema: nodeSchema } },
    }));
    let parsed = null;
    try { parsed = JSON.parse(r.choices[0].message.content); } catch {}
    items.push({ kind: "structured", text: item.text, type: parsed?.type ?? null, expectType: item.expectType, pass: parsed?.type === item.expectType });
  }
  const passed = items.filter((i) => i.pass).length;
  const mean = (xs) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);
  return {
    items, passed, total: items.length,
    meanPromptMs: mean(timings.map((t) => t.prompt_ms)),
    meanTokPerSec: mean(timings.map((t) => t.predicted_per_second)),
  };
}

// ---- embedding eval --------------------------------------------------------------------------
async function embed(port, inputs) {
  const r = await fetch("http://127.0.0.1:" + port + "/v1/embeddings", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ input: inputs }),
  });
  if (!r.ok) throw new Error("embeddings " + r.status + ": " + (await r.text()));
  const j = await r.json();
  return j.data.sort((a, b) => a.index - b.index).map((d) => d.embedding);
}

function truncNorm(v, d) {
  const s = v.slice(0, d);
  const n = Math.hypot(...s);
  return s.map((x) => x / n);
}

async function runEmbedding(srv, docs) {
  const DIMS = [128, 256, 512, 1024];
  const vecs = await embed(srv.port, docs.map((d) => d.text));
  const qPrefix = "Instruct: Given a question about a fantasy world, retrieve the lore entries that answer it.\nQuery: ";
  const qs = await embed(srv.port, eval_.embeddingQueries.map((q) => qPrefix + q.query));
  const dimOut = vecs[0].length;
  const recall = {};
  const queries = eval_.embeddingQueries.map((q) => ({ query: q.query, relevant: q.relevant }));
  for (const d of DIMS.filter((x) => x <= dimOut)) {
    const docV = vecs.map((v) => truncNorm(v, d));
    const r = { 1: 0, 3: 0, 5: 0 };
    eval_.embeddingQueries.forEach((q, qi) => {
      const qv = truncNorm(qs[qi], d);
      const ranked = docs
        .map((doc, i) => ({ key: doc.key, score: docV[i].reduce((a, x, j) => a + x * qv[j], 0) }))
        .sort((a, b) => b.score - a.score);
      for (const k of [1, 3, 5]) {
        const top = new Set(ranked.slice(0, k).map((x) => x.key));
        r[k] += q.relevant.filter((g) => top.has(g)).length / q.relevant.length;
      }
      if (d === dimOut) queries[qi].top3 = ranked.slice(0, 3).map((x) => ({ key: x.key, score: +x.score.toFixed(4) }));
    });
    const n = eval_.embeddingQueries.length;
    recall[d] = { "recall@1": +(r[1] / n).toFixed(3), "recall@3": +(r[3] / n).toFixed(3), "recall@5": +(r[5] / n).toFixed(3) };
  }
  return { dimensions: dimOut, recall, queries };
}

// ---- speed (--speed) -------------------------------------------------------------------------
const median = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};

// What else was busy: CPU load (all cores, percent) and GPU utilisation at the moment of a run.
function machineLoad() {
  let cpuPercent = null;
  try {
    cpuPercent = Number(execFileSync("powershell", ["-NoProfile", "-Command", "(Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average"], { encoding: "utf8" }).trim());
  } catch {}
  const gpuPercent = Number(execFileSync("nvidia-smi", ["--query-gpu=utilization.gpu", "--format=csv,noheader,nounits"], { encoding: "utf8" }).trim().split("\n")[0]);
  return { cpuPercent, gpuPercent };
}

// Prompt (512 tokens) and generation (128 tokens) speed from llama-bench, one row per test, each run's own sample.
function benchGeneration(model) {
  const loadBefore = machineLoad();
  const out = execFileSync(args.bin + "/llama-bench.exe", ["-m", args.models + "/" + model.file, "-ngl", "99", "-dev", args.device, "-p", "512", "-n", "128", "-r", String(args.speedRuns), "-b", "512", "-ub", "256", "-o", "json"], { encoding: "utf8", maxBuffer: 64 << 20 });
  const loadAfter = machineLoad();
  const rows = JSON.parse(out.slice(out.indexOf("[")));
  const pp = rows.find((r) => r.n_prompt === 512 && r.n_gen === 0);
  const tg = rows.find((r) => r.n_gen === 128 && r.n_prompt === 0);
  if (!pp || !tg) throw new Error("llama-bench rows missing for " + model.id);
  return {
    runs: args.speedRuns,
    promptTokPerSec: +median(pp.samples_ts).toFixed(1),
    promptSamples: pp.samples_ts.map((x) => +x.toFixed(1)),
    genTokPerSec: +median(tg.samples_ts).toFixed(1),
    genSamples: tg.samples_ts.map((x) => +x.toFixed(1)),
    loadBefore,
    loadAfter,
  };
}

// One embedding batch: every node's public text in one /v1/embeddings request, median wall time over the runs.
async function benchEmbeddingBatch(port, docs) {
  const texts = docs.map((d) => d.text);
  await embed(port, texts);
  const loadBefore = machineLoad();
  const ms = [];
  for (let i = 0; i < args.speedRuns; i++) {
    const t0 = performance.now();
    await embed(port, texts);
    ms.push(performance.now() - t0);
  }
  return { docs: texts.length, runs: args.speedRuns, batchMsMedian: +median(ms).toFixed(1), batchMsSamples: ms.map((x) => +x.toFixed(1)), loadBefore, loadAfter: machineLoad() };
}

// ---- main ------------------------------------------------------------------------------------
const khazan = readKhazan(args.khazan);
const docs = [
  ...khazan.nodes.map((n) => ({ key: n.key, text: publicText(n) })),
  ...eval_.synthetic.map((s) => ({ key: s.id, text: publicText({ title: s.title, labels: s.labels, hook: s.hook, traits: s.traits }) })),
];
const gpuName = execFileSync("nvidia-smi", ["--query-gpu=name", "--format=csv,noheader"], { encoding: "utf8" }).trim();
const driverVersion = execFileSync("nvidia-smi", ["--query-gpu=driver_version", "--format=csv,noheader"], { encoding: "utf8" }).trim();
const results = {
  date: new Date().toISOString(),
  llamaCpp: { tag: "b12900", commit: "441d04598", dir: args.bin },
  backend: args.backend,
  device: args.device,
  gpu: gpuName,
  driver: driverVersion,
  speed: args.speed ? { runs: args.speedRuns, promptTokens: 512, genTokens: 128 } : null,
  khazanNodes: khazan.nodes.length,
  khazanEdges: khazan.edges.length,
  syntheticNodes: eval_.synthetic.length,
  generation: [],
  embedding: [],
};
let port = 8290;

async function withServer(model, extra, fn) {
  const modelPath = args.models + "/" + model.file;
  const sha = await sha256(modelPath);
  const sizeBytes = statSync(modelPath).size;
  const before = gpuUsedMiB();
  const log = LOG_DIR + "/" + model.id + ".log";
  const srv = startServer({ model: modelPath, port: port++, extra, log, device: args.device });
  try {
    await waitHealthy(srv);
    const warmedUsed = gpuUsedMiB();
    const fp = footprint(log);
    const out = await fn(srv);
    return { id: model.id, file: model.file, source: model.source, sha256: sha, fileBytes: sizeBytes, licence: fp.licence, footprint: fp, nvidiaSmiDeltaMiB: warmedUsed - before, ...out };
  } finally {
    await stopServer(srv);
    await sleep(1500);
  }
}

for (const m of args.gen) {
  const r = await withServer(m, ["-c", String(args.ctx), "-np", "1", "-b", "512", "-ub", "256"], async (srv) => {
    await chat(srv.port, { max_tokens: 1, messages: [{ role: "user", content: "hi" }] });
    return runGeneration(srv, khazan);
  });
  // llama-bench loads the model itself, so it runs after the server has stopped and the footprint is already taken.
  if (args.speed) r.speed = benchGeneration(m);
  results.generation.push(r);
  console.log(m.id, "passed", r.passed + "/" + r.total, "gpu", (r.footprint.gpuTotalBytes / 1048576).toFixed(0), "MiB");
}

for (const m of args.emb) {
  const r = await withServer(m, ["--embeddings", "--pooling", "last", "-c", String(args.embCtx), "-np", "1", "-b", "2048", "-ub", "512"], async (srv) => {
    await embed(srv.port, ["warm-up"]);
    const out = await runEmbedding(srv, docs);
    return args.speed ? { ...out, speed: await benchEmbeddingBatch(srv.port, docs) } : out;
  });
  results.embedding.push(r);
  console.log(m.id, "recall@5 at 1024:", r.recall[1024]?.["recall@5"], "gpu", (r.footprint.gpuTotalBytes / 1048576).toFixed(0), "MiB");
}

writeFileSync(args.out, JSON.stringify(results, null, 2) + "\n");
console.log("wrote " + args.out);
