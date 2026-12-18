// Pins what the model download tells the DM: when it is offered, what it offers, and how progress reads.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  licenceLines,
  needsDownload,
  offerText,
  progressPercent,
  progressText,
  type AiStatus,
  type DownloadOffer,
} from "../../src/ai.ts";

const MIB = 1024 * 1024;

function unavailable(kind: string): AiStatus {
  return {
    state: "unavailable",
    unavailable: { kind, file: "Qwen_Qwen3.5-2B-Q4_K_M.gguf" } as AiStatus["unavailable"],
    tier: null,
    device: null,
    budgetBytes: null,
    notices: [],
  };
}

const offer: DownloadOffer = {
  configured: true,
  plan: {
    tierId: "small",
    tierLabel: "Small",
    device: "NVIDIA GeForce RTX 5060 Laptop GPU",
    files: [
      { path: "models/Qwen_Qwen3.5-2B-Q4_K_M.gguf", sizeBytes: 1331 * MIB },
      { path: "models/Qwen3-Embedding-0.6B-Q5_K_M.gguf", sizeBytes: 424 * MIB },
    ],
    totalBytes: 1755 * MIB,
    components: [
      { name: "Qwen_Qwen3.5-2B-Q4_K_M.gguf", licences: ["Apache-2.0"] },
      { name: "Qwen3-Embedding-0.6B-Q5_K_M.gguf", licences: ["Apache-2.0"] },
    ],
  },
};

test("a download is offered when a model or the engine is missing or damaged", () => {
  assert.equal(needsDownload(unavailable("modelMissing")), true);
  assert.equal(needsDownload(unavailable("checksumMismatch")), true);
  assert.equal(needsDownload(unavailable("engineMissing")), true);
  assert.equal(needsDownload(unavailable("nothingFits")), false);
  assert.equal(needsDownload({ ...unavailable("modelMissing"), state: "ready", unavailable: null }), false);
});

test("the offer names the tier, the GPU and the size", () => {
  assert.equal(
    offerText(offer),
    "AI needs the Small model for NVIDIA GeForce RTX 5060 Laptop GPU: 1.7 GB to download.",
  );
});

test("a build without a download address says where the files go instead", () => {
  assert.equal(
    offerText({ ...offer, configured: false }),
    "AI needs the Small model for NVIDIA GeForce RTX 5060 Laptop GPU. Downloads are not set up in this build: put the model files in the AI folder, then press Check Again.",
  );
});

test("progress reads as done of total with a whole percentage and the file name", () => {
  const p = { doneBytes: 1200 * MIB, totalBytes: 1755 * MIB, file: "models/Qwen_Qwen3.5-2B-Q4_K_M.gguf" };
  assert.equal(progressPercent(p), 68);
  assert.equal(progressText(p), "1.2 GB of 1.7 GB (68%) · Qwen_Qwen3.5-2B-Q4_K_M.gguf");
  assert.equal(progressPercent({ ...p, doneBytes: 0, totalBytes: 0 }), 0);
});

test("the offer names each model and the engine with its licence names", () => {
  assert.deepEqual(licenceLines(offer), [
    "Qwen_Qwen3.5-2B-Q4_K_M.gguf: Apache-2.0",
    "Qwen3-Embedding-0.6B-Q5_K_M.gguf: Apache-2.0",
  ]);
  const withEngine = {
    ...offer,
    plan: {
      ...offer.plan,
      components: [
        { name: "llama.cpp engine (vulkan)", licences: ["MIT", "Apache-2.0 WITH LLVM-exception"] },
        ...offer.plan.components,
      ],
    },
  };
  assert.deepEqual(licenceLines(withEngine)[0], "llama.cpp engine (vulkan): MIT, Apache-2.0 WITH LLVM-exception");
});
