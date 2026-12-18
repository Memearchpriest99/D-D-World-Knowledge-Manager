#!/usr/bin/env node
// Builds the model asset manifest (data/ai/model-assets.json) from local files, and optionally writes the
// release assets to upload. Nothing is uploaded: hosting the assets is a manual step (see ADR 0011).
//
// Usage:
//   node scripts/model-release/pack.mjs [--models <dir>] [--engine <dir> --backend <id>] [--out <dir>] [--part-size <bytes>]
//
// A run replaces only what it is given: without --models the model entries stay as they are, and with --engine
// only that backend's engine entries are replaced. Pinning the Vulkan engine and the models therefore never
// touches the CUDA entries, and the reverse.
//
//   --models     folder holding the tier file's .gguf files (checked against their pinned sha256)
//   --engine     llama.cpp release folder: llama-server and its DLLs and licence files become engine entries
//   --backend    the tier file's backend id that the engine folder is for (default vulkan). Vulkan's files sit
//                in bin/; any other backend's sit in bin/<id>/, and their release assets are named <id>-<file>
//                so no two parts share a name. NVIDIA's runtime libraries (cudart, cublas) are recorded under
//                NVIDIA's licence (ADR 0013).
//   --out        write every part here, named as the manifest names it (the release assets)
//   --part-size  bytes per part, default 1 GiB; must stay under GitHub Releases' 2 GiB limit
//
// The manifest's baseUrl is kept as it is; set it to the release's download address once assets are hosted.
import { createHash } from "node:crypto";
import { createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const TIERS = join(ROOT, "data/ai/model-tiers.json");
const MANIFEST = join(ROOT, "data/ai/model-assets.json");
const GIB = 1024 ** 3;
const MAX_PART = 2 * GIB - 1;

function args() {
  const out = { partSize: GIB, backend: "vulkan" };
  // Set by --models; the tier models are only re-hashed when this run is given them.
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i++) {
    const value = argv[i + 1];
    switch (argv[i]) {
      case "--models": out.models = value; i++; break;
      case "--engine": out.engine = value; i++; break;
      case "--backend": out.backend = value; i++; break;
      case "--out": out.out = value; i++; break;
      case "--part-size": out.partSize = Number(value); i++; break;
      default: throw new Error(`unknown argument ${argv[i]}`);
    }
  }
  if (!out.models && !out.engine) throw new Error("give --models <dir>, --engine <dir>, or both");
  if (!(out.partSize > 0 && out.partSize <= MAX_PART)) throw new Error("--part-size must be between 1 and 2 GiB - 1");
  return out;
}

/** Hashes a file and each part-sized slice of it in one pass; writes the slices to outDir when given. */
async function split(path, partSize, partName, outDir) {
  const size = statSync(path).size;
  const count = Math.max(1, Math.ceil(size / partSize));
  const whole = createHash("sha256");
  const parts = [];
  for (let i = 0; i < count; i++) {
    const start = i * partSize;
    const end = Math.min(size, start + partSize) - 1;
    const hash = createHash("sha256");
    const name = partName(i, count);
    const sink = outDir ? createWriteStream(join(outDir, name)) : null;
    for await (const chunk of createReadStream(path, { start, end, highWaterMark: 1 << 22 })) {
      hash.update(chunk);
      whole.update(chunk);
      if (sink && !sink.write(chunk)) await new Promise((r) => sink.once("drain", r));
    }
    if (sink) await new Promise((r, j) => sink.end((e) => (e ? j(e) : r())));
    parts.push({ name, sizeBytes: end - start + 1, sha256: hash.digest("hex") });
  }
  return { size, sha256: whole.digest("hex"), parts };
}

const opts = args();
if (opts.out) mkdirSync(opts.out, { recursive: true });
const tiers = JSON.parse(readFileSync(TIERS, "utf8"));
const previous = existsSync(MANIFEST) ? JSON.parse(readFileSync(MANIFEST, "utf8")) : {};
if (!tiers.backends.some((b) => b.id === opts.backend)) throw new Error(`the tier file has no backend ${opts.backend}`);
const previousFiles = previous.files ?? [];
const isEngine = (f) => f.path.startsWith("bin/");
const engineFolder = opts.backend === "vulkan" ? "bin" : `bin/${opts.backend}`;
const prefix = opts.backend === "vulkan" ? "" : `${opts.backend}-`;
const files = [];
const engineFiles = [];

if (opts.engine) {
  const names = readdirSync(opts.engine)
    // llama-server, the libraries it loads, and licence files; other tools' -impl libraries stay behind.
    .filter((n) => /^llama-server(\.exe)?$/i.test(n) || /\.dll$/i.test(n) || /^LICENSE/i.test(n))
    .filter((n) => !/-impl\.dll$/i.test(n) || /^llama-server-impl\.dll$/i.test(n))
    .sort();
  if (!names.some((n) => /^llama-server/i.test(n))) throw new Error(`no llama-server in ${opts.engine}`);
  for (const name of names) {
    const llvm = /^libomp|LLVM/i.test(name);
    // NVIDIA's runtime libraries and the NVIDIA licence and notice texts that travel with them (ADR 0013).
    const nvidia = /^(cudart|cublas)|^LICENSE-NVIDIA/i.test(name);
    const part = `${prefix}${name}`;
    const r = await split(join(opts.engine, name), opts.partSize, (i, n) => (n === 1 ? part : `${part}.part${i + 1}`), opts.out);
    engineFiles.push({
      path: `${engineFolder}/${name}`,
      sizeBytes: r.size,
      sha256: r.sha256,
      licence: nvidia ? "NVIDIA CUDA EULA" : llvm ? "Apache-2.0 WITH LLVM-exception" : "MIT",
      backend: opts.backend,
      parts: r.parts,
    });
    console.log(`engine  ${engineFolder}/${name}  ${r.parts.length} part(s)`);
  }
}
// Engine entries of the other backends, and the models when this run does not re-hash them, stay as they were.
const keptEngine = opts.engine
  ? previousFiles.filter((f) => isEngine(f) && f.backend !== opts.backend)
  : previousFiles.filter(isEngine);
files.push(...keptEngine, ...engineFiles);

const wanted = [...new Set(tiers.backends.flatMap((b) => b.tiers.flatMap((t) => [t.generation, t.embedding])))];
// The licence texts beside a model (models/LICENSE-*, ADR 0013) are not hashed from the models folder: they are
// kept as they were, even when --models re-hashes the model files, so a run never drops them.
const isModelNotice = (f) => /^models\/LICENSE/i.test(f.path);
if (!opts.models) files.push(...previousFiles.filter((f) => f.path.startsWith("models/")));
else files.push(...previousFiles.filter(isModelNotice));
for (const id of opts.models ? wanted : []) {
  const model = tiers.models.find((m) => m.id === id);
  const path = join(opts.models, model.file);
  const r = await split(path, opts.partSize, (i, n) => (n === 1 ? model.file : `${model.file}.part${i + 1}`), opts.out);
  if (r.sha256 !== model.sha256 || r.size !== model.sizeBytes) {
    throw new Error(`${model.file} does not match the tier file (sha256 ${r.sha256}, ${r.size} bytes)`);
  }
  files.push({
    path: `models/${model.file}`,
    sizeBytes: r.size,
    sha256: r.sha256,
    licence: model.licence,
    model: id,
    parts: r.parts,
  });
  console.log(`model   ${model.file}  ${r.parts.length} part(s)`);
}

const manifest = {
  schemaVersion: 2,
  note:
    "Pinned release assets for model delivery (ADR 0011), built by scripts/model-release/pack.mjs. Each part is a release asset named as listed; its URL is baseUrl/name unless the part has its own url. Validated against data/ai/model-tiers.json by crates/model-delivery.",
  baseUrl: previous.baseUrl ?? "",
  files,
};
writeFileSync(MANIFEST, JSON.stringify(manifest, null, 2) + "\n");
console.log(`wrote ${MANIFEST}${opts.out ? ` and ${files.reduce((n, f) => n + f.parts.length, 0)} assets to ${opts.out}` : ""}`);
