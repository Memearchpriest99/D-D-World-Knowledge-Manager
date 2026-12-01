// Onboarding (ADR 0014): the shapes the shell sends, and the panel's logic. The harness in crates/inference
// owns stages and prompts (data/onboarding/modes.json); this file decides what the DM sees.
import type { AiStatus } from "./ai";

export interface OnboardingStage {
  id: string;
  name: string;
  guidance: string;
  /** The assistant's first message when the stage starts. */
  opener: string;
}

export interface OnboardingMode {
  id: string;
  name: string;
  description: string;
  systemPrompt: string;
  stages: OnboardingStage[];
}

export interface ProposedLink {
  predicate: string;
  target: string;
  containment: boolean;
}

export interface NodeProposal {
  title: string;
  label: string | null;
  hook: string;
  traits: string[];
  links: ProposedLink[];
}

export interface TurnReply {
  reply: string;
  proposals: NodeProposal[];
}

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

export interface AcceptedProposal {
  node: { id: number; title: string };
  edges: unknown[];
  skippedLinks: string[];
}

/** What a new World's onboarding panel shows: wait for AI, offer the modes, or (AI off) the checklist. */
export type OnboardingView = "starting" | "modes" | "checklist";

export function onboardingView(status: AiStatus | null): OnboardingView {
  if (!status || status.state === "starting") return "starting";
  return status.state === "ready" ? "modes" : "checklist";
}

/** The no-AI checklist: each mode with its stage names, in order. */
export function checklist(modes: OnboardingMode[]): { mode: string; stages: string[] }[] {
  return modes.map((m) => ({ mode: m.name, stages: m.stages.map((s) => s.name) }));
}

export function stageLine(mode: OnboardingMode, stage: number): string {
  return `Stage ${stage + 1} of ${mode.stages.length}: ${mode.stages[stage]?.name ?? ""}`;
}

export type StageState = "done" | "current" | "todo";

/** Every stage of the mode, in order, marked against the stage the harness is on. */
export function stageSteps(mode: OnboardingMode, stage: number): { id: string; name: string; state: StageState }[] {
  return mode.stages.map((s, i) => ({
    id: s.id,
    name: s.name,
    state: i < stage ? "done" : i === stage ? "current" : "todo",
  }));
}

/** The stage after this one, or null at the last. Stages move on the DM's click, never the model's. */
export function nextStage(mode: OnboardingMode, stage: number): number | null {
  return stage + 1 < mode.stages.length ? stage + 1 : null;
}

/** A proposal as the edit form holds it: traits one per line. */
export interface ProposalForm {
  title: string;
  label: string;
  hook: string;
  traits: string;
}

export function formFromProposal(p: NodeProposal): ProposalForm {
  return { title: p.title, label: p.label ?? "", hook: p.hook, traits: p.traits.join("\n") };
}

/** The edited proposal: trimmed, blank traits dropped, links kept as proposed. */
export function proposalFromForm(form: ProposalForm, original: NodeProposal): NodeProposal {
  const label = form.label.trim();
  return {
    title: form.title.trim(),
    label: label === "" ? null : label,
    hook: form.hook.trim(),
    traits: form.traits
      .split("\n")
      .map((t) => t.trim())
      .filter((t) => t !== ""),
    links: original.links,
  };
}

export function linkText(link: ProposedLink): string {
  return `${link.predicate} ${link.target}${link.containment ? " (inside)" : ""}`;
}

/** Says which link targets were not in the World when a proposal was accepted, or null. */
export function skippedNote(skipped: string[]): string | null {
  if (skipped.length === 0) return null;
  return `Not linked: ${skipped.join(", ")} ${skipped.length === 1 ? "is" : "are"} not in the World yet.`;
}

// Onboarding summaries (ADR 0023): when onboarding ends, the model drafts a short summary of the Nodes it
// created (never the chat), the DM edits, saves or discards it, and only the saved summary is kept in the
// World, in place of the transcript.

/** A Node onboarding created, as the summary lists it. */
export interface CreatedNode {
  id: number;
  title: string;
}

/** The summary as it is saved (save_onboarding_summary). */
export interface OnboardingSummaryRecord {
  mode: string;
  modeName: string;
  text: string;
  nodes: CreatedNode[];
}

/** The Node ids of the accepted proposals, in the order they were accepted, each once. */
export function acceptedNodeIds(items: { state: string; nodeId?: number }[]): number[] {
  const ids: number[] = [];
  for (const item of items) {
    if (item.state === "accepted" && item.nodeId !== undefined && !ids.includes(item.nodeId)) ids.push(item.nodeId);
  }
  return ids;
}

/** What finishing leads to: a chat that created Nodes offers a summary, one that created none just ends, and
 * the no-AI checklist always offers one to write by hand (or skip). */
export function finishStep(path: "chat" | "checklist", accepted: number): "summary" | "done" {
  return path === "checklist" || accepted > 0 ? "summary" : "done";
}

/** The record saved for a summary: the mode (none for the no-AI checklist), the trimmed text, the Nodes. */
export function summaryRecord(mode: OnboardingMode | null, text: string, nodes: CreatedNode[]): OnboardingSummaryRecord {
  return { mode: mode?.id ?? "", modeName: mode?.name ?? "", text: text.trim(), nodes };
}

export function canSaveSummary(text: string): boolean {
  return text.trim() !== "";
}

export function createdNodesLine(nodes: CreatedNode[]): string {
  if (nodes.length === 0) return "No Nodes were created.";
  return `${nodes.length === 1 ? "Node" : "Nodes"} created: ${nodes.map((n) => n.title).join(", ")}`;
}

/** The button that leaves without saving: a model draft is discarded, an unwritten summary is skipped. */
export function summaryDismissLabel(drafted: boolean): string {
  return drafted ? "Discard" : "Skip";
}
