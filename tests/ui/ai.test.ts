// Pins what the AI panel and banner tell the DM: the forced-smaller-tier notice, the unavailable reasons,
// and how each GPU is described in the picker.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  backendReasonText,
  backendRows,
  bannerText,
  deviceLabel,
  deviceNotes,
  gigabytes,
  noticeText,
  statusLine,
  unavailableText,
  type AiStatus,
  type BackendChoice,
  type PickerDevice,
} from "../../src/ai.ts";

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

function status(partial: Partial<AiStatus>): AiStatus {
  return {
    state: "ready",
    unavailable: null,
    tier: null,
    device: null,
    budgetBytes: null,
    notices: [],
    backend: null,
    backends: [],
    benchmark: null,
    ...partial,
  };
}

test("memory is shown in GB with one decimal", () => {
  assert.equal(gigabytes(1800 * MIB), "1.8 GB");
  assert.equal(gigabytes(7131 * MIB), "7.0 GB");
  assert.equal(gigabytes(16 * 1024 * MIB), "16.0 GB");
});

test("a forced smaller tier names the tier, the device and its available memory", () => {
  assert.equal(
    noticeText({ kind: "smallerTier", tier: "Small", device: "Intel UHD", freeBytes: 1800 * MIB }),
    "Using Small model: Intel UHD has 1.8 GB available.",
  );
});

test("a saved GPU that is gone names both GPUs", () => {
  assert.equal(
    noticeText({ kind: "deviceGone", saved: "NVIDIA GeForce RTX 5060", using: "Intel Arc" }),
    "NVIDIA GeForce RTX 5060 is not present, so AI is using Intel Arc.",
  );
});

test("each unavailable reason reads as a plain sentence", () => {
  assert.equal(unavailableText({ kind: "noGpu" }), "No GPU that supports Vulkan was found.");
  assert.equal(
    unavailableText({ kind: "nothingFits", device: "Intel UHD", freeBytes: 1800 * MIB, neededFreeBytes: 3706 * MIB }),
    "Intel UHD has 1.8 GB available, and the smallest model needs 3.6 GB free.",
  );
  assert.equal(
    unavailableText({ kind: "deviceFailed", device: "Intel UHD" }),
    "Intel UHD crashed twice while loading a model. Retry it or choose another GPU.",
  );
  assert.equal(unavailableText({ kind: "modelMissing", file: "a.gguf" }), "The model file a.gguf is not installed.");
  assert.equal(unavailableText({ kind: "engineMissing" }), "The AI engine is not installed.");
  assert.equal(unavailableText({ kind: "selfTestFailed", device: "X", detail: "d" }), "The AI self-test failed on X.");
  assert.equal(unavailableText({ kind: "crashed", exit: 3 }), "The AI engine stopped.");
});

test("the banner shows only when AI is unavailable and says what still works", () => {
  assert.equal(bannerText(status({ state: "ready" })), null);
  assert.equal(bannerText(status({ state: "starting" })), null);
  assert.equal(
    bannerText(status({ state: "unavailable", unavailable: { kind: "noGpu" } })),
    "AI is off. No GPU that supports Vulkan was found. Everything else works without it.",
  );
});

test("the status line names the model and GPU when ready", () => {
  assert.equal(
    statusLine(status({ state: "ready", tier: { id: "large", label: "Large" }, device: rtx })),
    "AI is on: Large model on NVIDIA GeForce RTX 5060 Laptop GPU.",
  );
  assert.equal(statusLine(status({ state: "starting" })), "AI is starting…");
});

test("a picker row names the GPU with its memory and notes", () => {
  assert.equal(deviceLabel(rtx), "NVIDIA GeForce RTX 5060 Laptop GPU: 7.7 GB, 7.0 GB free");
  assert.deepEqual(deviceNotes(rtx), ["Fits the Large model"]);
  assert.deepEqual(deviceNotes({ ...rtx, integrated: true, failed: true, fits: null }), [
    "Integrated, shares system memory",
    "Crashed while loading",
    "Too little free memory for any model",
  ]);
});

const cudaRefused: BackendChoice = {
  id: "cuda",
  label: "CUDA",
  chosen: false,
  unusable: { kind: "driverTooOld", driverCuda: "11.8", required: "13.5" },
  deviceIndex: null,
  memorySource: null,
};
const vulkanUsed: BackendChoice = {
  id: "vulkan",
  label: "Vulkan",
  chosen: true,
  unusable: null,
  deviceIndex: 1,
  memorySource: null,
};

test("a refused backend says why in one sentence", () => {
  assert.equal(
    backendReasonText(cudaRefused),
    "The NVIDIA driver supports CUDA 11.8, but this build needs CUDA 13.5 or newer. Update the NVIDIA driver to use CUDA.",
  );
  assert.equal(
    backendReasonText({ ...cudaRefused, unusable: { kind: "libraryMissing" } }),
    "The NVIDIA driver library (nvcuda.dll) did not load.",
  );
  assert.equal(
    backendReasonText({ ...cudaRefused, unusable: { kind: "selfTestFailed", detail: "no text" } }),
    "Its first-run self-test failed with this driver, so it is skipped until the driver changes. no text",
  );
  assert.equal(
    backendReasonText({ ...cudaRefused, unusable: { kind: "loadFailed", detail: "no text" } }),
    "It did not load a model on this GPU with this driver, so it is skipped until the driver changes. no text",
  );
  assert.equal(
    backendReasonText({ ...cudaRefused, unusable: { kind: "loadCrashed", attempts: 2 } }),
    "It stopped while loading a model on this GPU 2 times in a row, so it is skipped until you retry the GPU from the picker.",
  );
});

test("a usable backend says whether it is used or comes after another", () => {
  assert.equal(backendReasonText(vulkanUsed), "It is the first backend that can run this GPU.");
  assert.equal(
    backendReasonText({ ...vulkanUsed, chosen: false }),
    "It can run this GPU, but another backend comes first.",
  );
});

test("the panel rows name the GPU and each backend's state", () => {
  assert.deepEqual(
    backendRows(status({ device: rtx, backend: "vulkan", backends: [cudaRefused, vulkanUsed] })),
    [
      "GPU: NVIDIA GeForce RTX 5060 Laptop GPU",
      "CUDA: not used. The NVIDIA driver supports CUDA 11.8, but this build needs CUDA 13.5 or newer. Update the NVIDIA driver to use CUDA.",
      "Vulkan: in use. It is the first backend that can run this GPU.",
    ],
  );
  assert.deepEqual(backendRows(status({ device: null })), []);
});

test("a CUDA row says when NVML is missing, so the free memory is Vulkan's reading", () => {
  const cudaWithoutNvml: BackendChoice = {
    id: "cuda",
    label: "CUDA",
    chosen: true,
    unusable: null,
    deviceIndex: 1,
    memorySource: "unavailable",
  };
  assert.equal(
    backendRows(status({ device: rtx, backend: "cuda", backends: [cudaWithoutNvml, vulkanUsed] }))[1],
    "CUDA: in use. It is the first backend that can run this GPU. NVML is not available for this GPU, so the free memory is Vulkan's reading, and a load is measured by the CUDA driver, which can miss memory other programs hold.",
  );
});

test("a CUDA row says nothing extra when NVML reads the GPU's memory", () => {
  const cudaWithNvml: BackendChoice = {
    id: "cuda",
    label: "CUDA",
    chosen: true,
    unusable: null,
    deviceIndex: 1,
    memorySource: "nvml",
  };
  assert.equal(
    backendRows(status({ device: rtx, backend: "cuda", backends: [cudaWithNvml, vulkanUsed] }))[1],
    "CUDA: in use. It is the first backend that can run this GPU.",
  );
});

test("when every backend refuses the GPU the reason names the device", () => {
  assert.equal(
    unavailableText({ kind: "noUsableBackend", device: "Intel UHD" }),
    "No AI backend can run on Intel UHD. The rows below say why each one cannot.",
  );
});

test("other programs' memory is named with its total, and the smaller model when it made the tier smaller (ticket 31)", () => {
  assert.equal(
    noticeText({ kind: "otherPrograms", bytes: 2899 * MIB, changedTier: true }),
    "About 2.8 GB of this GPU is in use by other programs, so a smaller model is used.",
  );
  assert.equal(
    noticeText({ kind: "otherPrograms", bytes: 7000 * MIB, changedTier: false }),
    "About 6.8 GB of this GPU is in use by other programs.",
  );
});
