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
  | { kind: "noUsableBackend"; device: string }
  | { kind: "crashed"; exit: number | null };

/** Why a backend cannot run on the GPU (crates/inference `Unusable`, ticket 08). */
export type BackendRefusal =
  | { kind: "notListed" }
  | { kind: "notNvidia" }
  | { kind: "libraryMissing" }
  | { kind: "driverTooOld"; driverCuda: string; required: string }
  | { kind: "noMatchingDevice" }
  | { kind: "selfTestFailed"; detail: string }
  | { kind: "loadFailed"; detail: string }
  | { kind: "loadCrashed"; attempts: number }
  | { kind: "overridden"; backend: string };

export interface BackendChoice {
  id: string;
  label: string;
  chosen: boolean;
  unusable: BackendRefusal | null;
  deviceIndex: number | null;
  /** Where CUDA's free memory comes from (ticket 25); null for the other backends. */
  memorySource: "nvml" | "unavailable" | null;
}

export type Notice =
  | { kind: "smallerTier"; tier: string; device: string; freeBytes: number }
  | { kind: "deviceGone"; saved: string; using: string }
  /** Other programs hold this much of the GPU's memory (ticket 31). Only a total: no process is named. */
  | { kind: "otherPrograms"; bytes: number; changedTier: boolean };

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

/** The rule's margin for switching off CUDA, in percent (crates/inference benchmark, ticket 11). */
const BENCHMARK_MARGIN_PERCENT = 15;

/** The machine's load when the benchmark looked at it; null where it could not be read. */
export interface BusyLoad {
  cpuPercent: number | null;
  gpuPercent: number | null;
}

/** Why the benchmark did not decide, or what it decided (crates/inference `BenchOutcome`, tickets 11 and 28). */
export type BenchOutcome =
  | { kind: "ran" }
  | { kind: "cached" }
  | { kind: "off" }
  | { kind: "running" }
  | { kind: "stoppedAiInUse" }
  | { kind: "skippedBusy"; load: BusyLoad }
  | { kind: "abortedBusy"; load: BusyLoad }
  | { kind: "timedOut" }
  | { kind: "failed"; detail: string }
  | { kind: "needsDownload"; backends: string[] };

/** One backend's median of its timed runs. */
export interface BenchmarkSummary {
  backend: string;
  label: string;
  runs: number;
  firstTokenMs: number;
  genTps: number;
  embedBatchMs: number;
}

/** The benchmark's result for the GPU in use (crates/inference `BenchmarkReport`, ticket 11). */
export interface BenchmarkReport {
  outcome: BenchOutcome;
  ruleChoice: string;
  chosen: string;
  results: BenchmarkSummary[];
  combined: Record<string, number>;
  measuredAt: number | null;
}

export interface AiStatus {
  state: AiState;
  unavailable: Unavailable | null;
  tier: TierSummary | null;
  device: Gpu | null;
  budgetBytes: number | null;
  notices: Notice[];
  /** The backend the GPU runs on, such as `cuda` or `vulkan`. */
  backend: string | null;
  /** Every backend in preference order, with its answer for the GPU in use. */
  backends: BackendChoice[];
  /** The backend benchmark for the GPU in use, or null when the GPU has one usable backend (ticket 11). */
  benchmark: BenchmarkReport | null;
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
    case "otherPrograms": {
      const held = `About ${gigabytes(notice.bytes)} of this GPU is in use by other programs`;
      return notice.changedTier ? `${held}, so a smaller model is used.` : `${held}.`;
    }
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
    case "noUsableBackend":
      return `No AI backend can run on ${reason.device}. The rows below say why each one cannot.`;
    case "crashed":
      return "The AI engine stopped.";
  }
}

/** Why a backend is or is not used for the GPU, as one sentence (ticket 08). */
export function backendReasonText(choice: BackendChoice): string {
  const refusal = choice.unusable;
  if (!refusal) {
    return choice.chosen
      ? "It is the first backend that can run this GPU."
      : "It can run this GPU, but another backend comes first.";
  }
  switch (refusal.kind) {
    case "notListed":
      return "It does not list this GPU.";
    case "notNvidia":
      return "CUDA runs only on NVIDIA GPUs.";
    case "libraryMissing":
      return "The NVIDIA driver library (nvcuda.dll) did not load.";
    case "driverTooOld":
      return `The NVIDIA driver supports CUDA ${refusal.driverCuda}, but this build needs CUDA ${refusal.required} or newer. Update the NVIDIA driver to use CUDA.`;
    case "noMatchingDevice":
      return "CUDA does not list this GPU.";
    case "selfTestFailed":
      return `Its first-run self-test failed with this driver, so it is skipped until the driver changes. ${refusal.detail}`;
    case "loadFailed":
      return `It did not load a model on this GPU with this driver, so it is skipped until the driver changes. ${refusal.detail}`;
    case "loadCrashed":
      return `It stopped while loading a model on this GPU ${refusal.attempts} times in a row, so it is skipped until you retry the GPU from the picker.`;
    case "overridden":
      return `The developer setting selects the ${refusal.backend} backend.`;
  }
}

/** The CUDA row's note when NVML is not available for the GPU (ticket 25). */
const NVML_UNAVAILABLE_TEXT =
  "NVML is not available for this GPU, so the free memory is Vulkan's reading, and a load is measured by the CUDA driver, which can miss memory other programs hold.";

/** The AI panel's rows for the GPU in use and each backend, or none when there is no GPU. */
export function backendRows(status: AiStatus): string[] {
  if (!status.device) return [];
  const rows = [`GPU: ${status.device.name}`];
  for (const choice of status.backends) {
    const note = choice.memorySource === "unavailable" ? ` ${NVML_UNAVAILABLE_TEXT}` : "";
    rows.push(`${choice.label}: ${choice.chosen ? "in use" : "not used"}. ${backendReasonText(choice)}${note}`);
  }
  return rows;
}

function backendLabel(status: AiStatus, id: string): string {
  return status.backends.find((b) => b.id === id)?.label ?? id;
}

function loadText(load: BusyLoad): string {
  const cpu = load.cpuPercent === null ? "CPU unknown" : `CPU ${Math.round(load.cpuPercent)}%`;
  const gpu = load.gpuPercent === null ? "GPU unknown" : `GPU ${Math.round(load.gpuPercent)}%`;
  return `(${cpu}, ${gpu})`;
}

function summaryText(summary: BenchmarkSummary): string {
  return `${summary.label}: ${summary.genTps.toFixed(1)} tokens a second, first token ${Math.round(summary.firstTokenMs)} ms, 24-text embedding batch ${Math.round(summary.embedBatchMs)} ms.`;
}

/** Why the timed result kept the rule's backend or switched to another, in one sentence. */
function decisionText(report: BenchmarkReport, rule: string, chosen: string): string {
  if (report.chosen !== report.ruleChoice) {
    const ratio = (report.combined[report.chosen] ?? 0).toFixed(2);
    return `Switched to ${chosen}: it is ${ratio} times ${rule} on the combined result, past the ${BENCHMARK_MARGIN_PERCENT}% margin.`;
  }
  const others = report.results.filter((r) => r.backend !== report.ruleChoice);
  const best = others.reduce<BenchmarkSummary | null>(
    (top, r) => (top === null || (report.combined[r.backend] ?? 0) > (report.combined[top.backend] ?? 0) ? r : top),
    null,
  );
  if (best === null) return `Kept ${rule}: no other backend was timed.`;
  const ratio = (report.combined[best.backend] ?? 0).toFixed(2);
  return `Kept ${rule}: ${best.label} is ${ratio} times ${rule} on the combined result, short of the ${BENCHMARK_MARGIN_PERCENT}% margin.`;
}

/** When the verdict names another backend, the row that says it applies from the next start (ticket 28). */
function nextStartRows(status: AiStatus, report: BenchmarkReport, inUse: string): string[] {
  if (report.chosen === status.backend) return [];
  return [`${backendLabel(status, report.chosen)} is used from the next start; ${inUse} serves AI until then.`];
}

/**
 * The benchmark's rows for the AI panel: each backend's median and whether the rule's choice stood (ticket 11).
 * Every row that says a backend is used names the rule's choice, so a fallback is never silent.
 */
export function benchmarkRows(status: AiStatus): string[] {
  const report = status.benchmark;
  if (!report) return [];
  const rule = backendLabel(status, report.ruleChoice);
  // The backend serving AI now; a verdict that differs applies only from the next start (ticket 28).
  const inUse = backendLabel(status, status.backend ?? report.ruleChoice);
  switch (report.outcome.kind) {
    case "ran":
      return [
        ...report.results.map(summaryText),
        decisionText(report, rule, backendLabel(status, report.chosen)),
        ...nextStartRows(status, report, inUse),
      ];
    case "cached":
      return [
        "Benchmark result cached for this GPU, driver and engine builds.",
        ...report.results.map(summaryText),
        decisionText(report, rule, backendLabel(status, report.chosen)),
        ...nextStartRows(status, report, inUse),
      ];
    case "running":
      return [`Benchmark running in the background. ${inUse} serves AI meanwhile.`];
    case "stoppedAiInUse":
      return [`Benchmark stopped, AI was in use. ${inUse} is used; it is timed again on a quiet start.`];
    case "off":
      return [`Benchmark is off (developer setting). ${rule} is used.`];
    case "skippedBusy":
      return [
        `Benchmark skipped: the machine is busy ${loadText(report.outcome.load)}. ${rule} is used; it is timed on a quiet start.`,
      ];
    case "abortedBusy":
      return [`Benchmark stopped: the machine became busy ${loadText(report.outcome.load)}. ${rule} is used.`];
    case "timedOut":
      return [`Benchmark stopped at its time limit. ${rule} is used.`];
    case "failed":
      return [`Benchmark failed: ${report.outcome.detail}. ${rule} is used.`];
    case "needsDownload":
      return [
        `Benchmark waits for the ${report.outcome.backends.map((id) => backendLabel(status, id)).join(" and ")} engine to download.`,
      ];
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
    /** Each model and the engine in the download, with the licence names its files carry (ticket 17). */
    components: { name: string; licences: string[] }[];
    /** Every missing file is a licence or notice text (ticket 27): AI works while they download. */
    licencesOnly: boolean;
    totalBytes: number;
  };
  /** The extra files only the backend benchmark needs, when it is waiting for them (ticket 11). */
  benchmark: { backends: string[]; labels: string[]; bytes: number } | null;
}

/** Each model and engine in the download with its licence names, one line each (ticket 17). */
export function licenceLines(offer: DownloadOffer): string[] {
  return offer.plan.components.map((c) => `${c.name}: ${c.licences.join(", ")}`);
}

/** Shown under the licence lines: the texts travel with the files (ADR 0013). */
export const LICENCE_TEXT_NOTE = "Each licence and notice text is saved in the AI folder beside its files.";

export interface DownloadProgress {
  doneBytes: number;
  totalBytes: number;
  /** The file being fetched, as a path in the model folder. */
  file: string;
}

/** AI is off because a model or the engine is missing or damaged: a download can fix it. */
export function needsDownload(status: AiStatus): boolean {
  // The benchmark waits for another engine: the offer names it, and AI works meanwhile on the rule's backend.
  if (status.benchmark?.outcome.kind === "needsDownload") return true;
  if (status.state !== "unavailable" || !status.unavailable) return false;
  return ["modelMissing", "checksumMismatch", "engineMissing"].includes(status.unavailable.kind);
}

/**
 * The offer's sentence. `aiOn` says AI is running now: a download then never stops it, and the new files take
 * effect at Check Again (ticket 27).
 */
export function offerText(offer: DownloadOffer, aiOn = false): string {
  if (offer.plan.licencesOnly) return licenceOfferText(offer, aiOn);
  const what = `AI needs the ${offer.plan.tierLabel} model${offer.plan.device ? ` for ${offer.plan.device}` : ""}`;
  if (!offer.configured) {
    return `${what}. Downloads are not set up in this build: put the model files in the AI folder, then press Check Again.`;
  }
  const benchmark = offer.benchmark
    ? ` ${gigabytes(offer.benchmark.bytes)} of that is for the backend benchmark, which times ${offer.benchmark.labels.join(" and ")} on this GPU.`
    : "";
  const text = `${what}: ${gigabytes(offer.plan.totalBytes)} to download.${benchmark}`;
  return aiOn ? `${text} AI keeps working until you press Check Again.` : text;
}

/** Only licence texts are missing: every model and the engine are in place, so AI is not affected (ticket 27). */
function licenceOfferText(offer: DownloadOffer, aiOn: boolean): string {
  const lead = "Only licence texts are missing from the AI folder.";
  if (!offer.configured) {
    return `${lead} Downloads are not set up in this build: put the texts in the AI folder, then press Check Again.`;
  }
  return aiOn ? `${lead} AI keeps working while they download.` : lead;
}

/** The download is offered whenever AI has a status, on or off, and not while AI is still starting (ticket 27). */
export function offerWanted(status: AiStatus | null): boolean {
  return status !== null && status.state !== "starting";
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
