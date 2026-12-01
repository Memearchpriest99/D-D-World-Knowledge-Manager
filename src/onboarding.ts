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
