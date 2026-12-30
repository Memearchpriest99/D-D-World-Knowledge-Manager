// World Rules as pinned context (ADR 0027): the status the Label catalogue reads from the shell, and the warning it
// shows when the pinned text leaves rules out. Pure: no invoke here, so tests/ui can check the wording.

export interface PinnedRule {
  id: number;
  title: string;
}

/**
 * The pinned text and how it fits its budget: the engine's PinnedContext from the shell's world_rules_status (with their
 * secret texts, as the Lore Assistant gets them).
 */
export interface WorldRulesStatus {
  text: string;
  budgetTokens: number;
  tokens: number;
  included: PinnedRule[];
  leftOut: PinnedRule[];
}

/**
 * The warning for the World Rules Label, or null when every rule fits. It names every rule left out, in the order
 * the pinned text takes them, so the DM can see which rules the model reads only when a question finds them.
 */
export function leftOutWarning(status: WorldRulesStatus): string | null {
  const count = status.leftOut.length;
  if (count === 0) return null;
  const names = status.leftOut.map((rule) => rule.title).join(", ");
  const subject = count === 1 ? "1 World Rule is" : `${count} World Rules are`;
  const pronoun = count === 1 ? "it" : "them";
  return `${subject} left out of the pinned text (${names}). The model reads ${pronoun} only when a question finds ${pronoun}. The pinned rules have a budget of ${status.budgetTokens} tokens; shorten the rules to fit.`;
}
