// Pins what the AI panel tells the DM about the backend benchmark (ticket 11): the rows for each outcome, the
// download offer that names the extra engine, and that a waiting benchmark asks for the download.
import { test } from "node:test";
import assert from "node:assert/strict";
import { benchmarkRows, needsDownload, offerText, type AiStatus, type BackendChoice, type DownloadOffer, type PickerDevice } from "../../src/ai.ts";

const MIB = 1024 * 1024;
const rtx: PickerDevice = {
  key: "10de:2d19:NVIDIA GeForce RTX 5060 Laptop GPU",
  index: 1,
  name: "NVIDIA GeForce RTX 5060 Laptop GPU",
  integrated: false,
  deviceLocalBytes: 7899 * MIB,
  freeBytes: 7131 * MIB,
  freeMeasured: true,
  selected: true,
  failed: false,
  fits: { id: "large", label: "Large" },
};

const cudaRule: BackendChoice = { id: "cuda", label: "CUDA", chosen: true, unusable: null, deviceIndex: 1, memorySource: "nvml" };
const vulkanBehind: BackendChoice = { id: "vulkan", label: "Vulkan", chosen: false, unusable: null, deviceIndex: 1, memorySource: null };

function status(partial: Partial<AiStatus>): AiStatus {
  return {
    state: "ready",
    unavailable: null,
    tier: null,
    device: rtx,
    budgetBytes: null,
    notices: [],
    backend: "cuda",
    backends: [cudaRule, vulkanBehind],
    benchmark: null,
    ...partial,
  };
}

function timed(backend: string, label: string, genTps: number, firstTokenMs: number, embedBatchMs: number) {
  return { backend, label, runs: 3, firstTokenMs, genTps, embedBatchMs };
}

const cudaAndVulkan = [timed("cuda", "CUDA", 127.4, 100, 200), timed("vulkan", "Vulkan", 131, 98, 240)];
const rule = { ruleChoice: "cuda", chosen: "cuda", results: [], combined: {}, measuredAt: null };

test("a benchmark that keeps CUDA shows each backend's median and why it was kept", () => {
  const rows = benchmarkRows(
    status({
      benchmark: {
        outcome: { kind: "ran" },
        ruleChoice: "cuda",
        chosen: "cuda",
        results: cudaAndVulkan,
        combined: { cuda: 1, vulkan: 1.04 },
        measuredAt: 1,
      },
    }),
  );
  assert.deepEqual(rows, [
    "CUDA: 127.4 tokens a second, first token 100 ms, 24-text embedding batch 200 ms.",
    "Vulkan: 131.0 tokens a second, first token 98 ms, 24-text embedding batch 240 ms.",
    "Kept CUDA: Vulkan is 1.04 times CUDA on the combined result, short of the 15% margin.",
  ]);
});

test("a benchmark that switches says it switched and by how much", () => {
  const rows = benchmarkRows(
    status({
      backend: "vulkan",
      benchmark: {
        outcome: { kind: "ran" },
        ruleChoice: "cuda",
        chosen: "vulkan",
        results: cudaAndVulkan,
        combined: { cuda: 1, vulkan: 1.25 },
        measuredAt: 1,
      },
    }),
  );
  assert.equal(rows.at(-1), "Switched to Vulkan: it is 1.25 times CUDA on the combined result, past the 15% margin.");
});

test("a cached result is named as cached", () => {
  const rows = benchmarkRows(
    status({
      benchmark: {
        outcome: { kind: "cached" },
        ruleChoice: "cuda",
        chosen: "cuda",
        results: cudaAndVulkan,
        combined: { cuda: 1, vulkan: 1.04 },
        measuredAt: 1,
      },
    }),
  );
  assert.equal(rows[0], "Benchmark result cached for this GPU, driver and engine builds.");
});

test("a skipped or aborted benchmark names the busy load and keeps the rule's choice", () => {
  assert.deepEqual(
    benchmarkRows(
      status({
        benchmark: { outcome: { kind: "skippedBusy", load: { cpuPercent: 70, gpuPercent: 3 } }, ...rule },
      }),
    ),
    ["Benchmark skipped: the machine is busy (CPU 70%, GPU 3%). CUDA is used; it is timed on a quiet start."],
  );
  assert.deepEqual(
    benchmarkRows(
      status({
        benchmark: { outcome: { kind: "abortedBusy", load: { cpuPercent: null, gpuPercent: 3 } }, ...rule },
      }),
    ),
    ["Benchmark stopped: the machine became busy (CPU unknown, GPU 3%). CUDA is used."],
  );
});

test("a timed out, failed or off benchmark keeps the rule's choice in one sentence", () => {
  assert.deepEqual(benchmarkRows(status({ benchmark: { outcome: { kind: "timedOut" }, ...rule } })), [
    "Benchmark stopped at its time limit. CUDA is used.",
  ]);
  assert.deepEqual(benchmarkRows(status({ benchmark: { outcome: { kind: "failed", detail: "no reply" }, ...rule } })), [
    "Benchmark failed: no reply. CUDA is used.",
  ]);
  assert.deepEqual(benchmarkRows(status({ benchmark: { outcome: { kind: "off" }, ...rule } })), [
    "Benchmark is off (developer setting). CUDA is used.",
  ]);
});

test("a benchmark waiting for an engine download is named, and AI then offers the download", () => {
  const waiting = status({ benchmark: { outcome: { kind: "needsDownload", backends: ["vulkan"] }, ...rule } });
  assert.deepEqual(benchmarkRows(waiting), ["Benchmark waits for the Vulkan engine to download."]);
  assert.equal(needsDownload(waiting), true, "the download offer is shown while the benchmark waits");
  assert.equal(needsDownload(status({ benchmark: null })), false);
});

test("no benchmark means no benchmark rows", () => {
  assert.deepEqual(benchmarkRows(status({})), []);
});

test("the download offer says how much of it is for the benchmark", () => {
  const offer: DownloadOffer = {
    configured: true,
    plan: {
      tierId: "large",
      tierLabel: "Large",
      device: "NVIDIA GeForce RTX 5060 Laptop GPU",
      files: [],
      components: [],
      totalBytes: 3.2 * 1024 ** 3,
      licencesOnly: false,
    },
    benchmark: { backends: ["vulkan"], labels: ["Vulkan"], bytes: 0.8 * 1024 ** 3 },
  };
  assert.equal(
    offerText(offer),
    "AI needs the Large model for NVIDIA GeForce RTX 5060 Laptop GPU: 3.2 GB to download. 0.8 GB of that is for the backend benchmark, which times Vulkan on this GPU.",
  );
  assert.equal(
    offerText({ ...offer, benchmark: null }),
    "AI needs the Large model for NVIDIA GeForce RTX 5060 Laptop GPU: 3.2 GB to download.",
  );
});

test("a running benchmark says it runs in the background and which backend serves AI meanwhile", () => {
  const rows = benchmarkRows(
    status({
      benchmark: { outcome: { kind: "running" }, ruleChoice: "cuda", chosen: "cuda", results: [], combined: {}, measuredAt: null },
    }),
  );
  assert.deepEqual(rows, ["Benchmark running in the background. CUDA serves AI meanwhile."]);
});

test("a benchmark stopped because AI was in use says so and that the rule's backend stands", () => {
  const rows = benchmarkRows(
    status({
      benchmark: { outcome: { kind: "stoppedAiInUse" }, ruleChoice: "cuda", chosen: "cuda", results: [], combined: {}, measuredAt: null },
    }),
  );
  assert.deepEqual(rows, ["Benchmark stopped, AI was in use. CUDA is used; it is timed again on a quiet start."]);
});

test("a switch the benchmark decided says it applies from the next start, not to the backend running now", () => {
  const rows = benchmarkRows(
    status({
      backend: "cuda",
      benchmark: {
        outcome: { kind: "ran" },
        ruleChoice: "cuda",
        chosen: "vulkan",
        results: cudaAndVulkan,
        combined: { cuda: 1, vulkan: 1.25 },
        measuredAt: 1,
      },
    }),
  );
  assert.equal(rows.at(-1), "Vulkan is used from the next start; CUDA serves AI until then.");
});
