// Pins what the AI panel and banner tell the DM: the forced-smaller-tier notice, the unavailable reasons,
// and how each GPU is described in the picker.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  bannerText,
  deviceLabel,
  deviceNotes,
  gigabytes,
  noticeText,
  statusLine,
  unavailableText,
  type AiStatus,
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
  return { state: "ready", unavailable: null, tier: null, device: null, budgetBytes: null, notices: [], ...partial };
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
