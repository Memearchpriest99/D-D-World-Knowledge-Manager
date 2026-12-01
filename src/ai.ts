// Words for the AI panel and banner. The supervisor (crates/inference) sends structured values; this
// file turns them into what the DM reads.

export type AiState = "starting" | "ready" | "unavailable";

export type Unavailable =
  | { kind: "noGpu" }
  | { kind: "nothingFits"; device: string; freeBytes: number; neededFreeBytes: number }
  | { kind: "deviceFailed"; device: string }
  | { kind: "loadCrashed"; device: string; exit: number | null }
  | { kind: "loadFailed"; device: string; detail: string }
  | { kind: "engineMissing" }
  | { kind: "modelMissing"; file: string }
  | { kind: "checksumMismatch"; file: string }
  | { kind: "selfTestFailed"; device: string; detail: string }
  | { kind: "crashed"; exit: number | null };

export type Notice =
  | { kind: "smallerTier"; tier: string; device: string; freeBytes: number }
  | { kind: "deviceGone"; saved: string; using: string };

export interface TierSummary {
  id: string;
  label: string;
}

export interface Gpu {
  key: string;
  index: number;
  name: string;
  integrated: boolean;
  deviceLocalBytes: number;
  freeBytes: number;
  freeMeasured: boolean;
}

export interface AiStatus {
  state: AiState;
  unavailable: Unavailable | null;
  tier: TierSummary | null;
  device: Gpu | null;
  budgetBytes: number | null;
  notices: Notice[];
}

export interface PickerDevice extends Gpu {
  selected: boolean;
  failed: boolean;
  fits: TierSummary | null;
}

/** Memory as Windows shows it: binary gigabytes with one decimal, labelled GB. */
export function gigabytes(bytes: number): string {
  return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
}

export function noticeText(notice: Notice): string {
  switch (notice.kind) {
    case "smallerTier":
      return `Using ${notice.tier} model: ${notice.device} has ${gigabytes(notice.freeBytes)} available.`;
    case "deviceGone":
      return `${notice.saved} is not present, so AI is using ${notice.using}.`;
  }
}

export function unavailableText(reason: Unavailable): string {
  switch (reason.kind) {
    case "noGpu":
      return "No GPU that supports Vulkan was found.";
    case "nothingFits":
      return `${reason.device} has ${gigabytes(reason.freeBytes)} available, and the smallest model needs ${gigabytes(reason.neededFreeBytes)} free.`;
    case "deviceFailed":
      return `${reason.device} crashed twice while loading a model. Retry it or choose another GPU.`;
    case "loadCrashed":
      return `The AI engine stopped while loading a model on ${reason.device}.`;
    case "loadFailed":
      return `The model did not load on ${reason.device}.`;
    case "engineMissing":
      return "The AI engine is not installed.";
    case "modelMissing":
      return `The model file ${reason.file} is not installed.`;
    case "checksumMismatch":
      return `The model file ${reason.file} is damaged.`;
    case "selfTestFailed":
      return `The AI self-test failed on ${reason.device}.`;
    case "crashed":
      return "The AI engine stopped.";
  }
}

/** The persistent banner's text, or null when there is no banner (AI is on or still starting). */
export function bannerText(status: AiStatus): string | null {
  if (status.state !== "unavailable" || !status.unavailable) return null;
  return `AI is off. ${unavailableText(status.unavailable)} Everything else works without it.`;
}

export function statusLine(status: AiStatus): string {
  switch (status.state) {
    case "starting":
      return "AI is starting…";
    case "ready":
      return `AI is on: ${status.tier?.label ?? "a"} model on ${status.device?.name ?? "the GPU"}.`;
    case "unavailable":
      return status.unavailable ? `AI is off. ${unavailableText(status.unavailable)}` : "AI is off.";
  }
}

export function deviceLabel(device: PickerDevice): string {
  return `${device.name}: ${gigabytes(device.deviceLocalBytes)}, ${gigabytes(device.freeBytes)} free`;
}

export function deviceNotes(device: PickerDevice): string[] {
  const notes: string[] = [];
  if (device.integrated) notes.push("Integrated, shares system memory");
  if (device.failed) notes.push("Crashed while loading");
  notes.push(device.fits ? `Fits the ${device.fits.label} model` : "Too little free memory for any model");
  return notes;
}

// The model download (ADR 0011): the shell sends the plan and progress (crates/model-delivery).

export interface DownloadOffer {
  /** False when this build has no download address. */
  configured: boolean;
  plan: {
    tierId: string;
    tierLabel: string;
    device: string | null;
    files: { path: string; sizeBytes: number }[];
    totalBytes: number;
  };
}

export interface DownloadProgress {
  doneBytes: number;
  totalBytes: number;
  /** The file being fetched, as a path in the model folder. */
  file: string;
}

/** AI is off because a model or the engine is missing or damaged: a download can fix it. */
export function needsDownload(status: AiStatus): boolean {
  if (status.state !== "unavailable" || !status.unavailable) return false;
  return ["modelMissing", "checksumMismatch", "engineMissing"].includes(status.unavailable.kind);
}

export function offerText(offer: DownloadOffer): string {
  const what = `AI needs the ${offer.plan.tierLabel} model${offer.plan.device ? ` for ${offer.plan.device}` : ""}`;
  if (!offer.configured) {
    return `${what}. Downloads are not set up in this build: put the model files in the AI folder, then press Check Again.`;
  }
  return `${what}: ${gigabytes(offer.plan.totalBytes)} to download.`;
}

/** Whole percent done, rounded down so 100% means finished. */
export function progressPercent(p: DownloadProgress): number {
  if (p.totalBytes <= 0) return 0;
  return Math.floor((p.doneBytes / p.totalBytes) * 100);
}

export function progressText(p: DownloadProgress): string {
  const name = p.file.split("/").pop() ?? p.file;
  return `${gigabytes(p.doneBytes)} of ${gigabytes(p.totalBytes)} (${progressPercent(p)}%) · ${name}`;
}
