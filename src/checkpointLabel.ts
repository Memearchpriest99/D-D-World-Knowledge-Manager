// Plain wording for the "Restore an earlier version" list (ticket 30). Pure: the clock is passed in,
// and times are read in local time. Nothing technical (no ids, file names or revision numbers).

export interface CheckpointEntry {
  id: string;
  // UTC, RFC 3339 to the second, e.g. 2026-11-30T14:32:05Z.
  taken_at: string;
  revision: number;
  changes: number;
}

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];
const DAY_MS = 86_400_000;

const pad = (n: number) => String(n).padStart(2, "0");

// Whole calendar days from the taken day to today, by local date (immune to daylight saving).
function calendarDaysAgo(taken: Date, now: Date): number {
  const takenDay = Date.UTC(taken.getFullYear(), taken.getMonth(), taken.getDate());
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.round((today - takenDay) / DAY_MS);
}

export function checkpointWhen(takenAt: string, now: Date): string {
  const taken = new Date(takenAt);
  const time = `${pad(taken.getHours())}:${pad(taken.getMinutes())}`;
  const daysAgo = calendarDaysAgo(taken, now);
  if (daysAgo <= 0) return `Today ${time}`;
  if (daysAgo === 1) return `Yesterday ${time}`;
  const year = taken.getFullYear() === now.getFullYear() ? "" : ` ${taken.getFullYear()}`;
  return `${WEEKDAYS[taken.getDay()]} ${taken.getDate()} ${MONTHS[taken.getMonth()]}${year}, ${time}`;
}

export function checkpointChanges(changes: number): string {
  return changes === 1 ? "1 change" : `${changes} changes`;
}

// One line of the restore list: when, then how many changes.
export function checkpointLabel(entry: CheckpointEntry, now: Date): string {
  return `${checkpointWhen(entry.taken_at, now)}, ${checkpointChanges(entry.changes)}`;
}

// The confirmation question. `when` is the checkpointWhen wording, e.g. "Today 14:32".
export function restoreConfirmText(when: string): string {
  return `Restore the version from ${when}? Your current work is saved as a version first, so you can come back.`;
}

// The non-blocking status shown after a successful restore.
export function restoredNotice(when: string): string {
  return `Restored the version from ${when}.`;
}

// What a restore does with the Lore Assistant's chats (ADR 0023). The values are the engine's
// RestoreChats choices; the first is the default.
export type RestoreChats = "keep_current" | "as_they_were";

export const restoreChatsChoices: readonly { value: RestoreChats; label: string; detail: string }[] = [
  {
    value: "keep_current",
    label: "Keep my current chats",
    detail: "Your Lore Assistant chats stay as they are now.",
  },
  {
    value: "as_they_were",
    label: "Restore the chats as they were in that version",
    detail:
      "Chats started since then are removed, and chats continued since then go back to how they were. " +
      "Chats you deleted do not come back: deleting removes a chat from every earlier version.",
  },
];
