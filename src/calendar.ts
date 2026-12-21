// The World calendar (ADR 0026, ticket 01): the wire shapes the engine sends, the derived weeks display and the
// small rules the Settings editor needs. Pure logic: no React, no invoke, so node --test can pin it. The engine owns
// every rule that refuses a calendar; the editor only shapes what it sends.

export type CalendarPreset = "earthStyle" | "simple12x30" | "blank";

export interface CalendarDate {
  year: number;
  month: number;
  day: number;
}

export interface LeapRule {
  every: number;
  month: number;
  days: number;
}

export interface CalendarMonth {
  number: number;
  name: string;
  days: number;
  outsideWeek: boolean;
  weeks: number;
  leftoverDays: number;
}

export interface Calendar {
  months: CalendarMonth[];
  weekdays: string[];
  daysPerWeek: number;
  leap: LeapRule | null;
  present: CalendarDate;
}

export interface MonthInput {
  name: string;
  days: number;
  outsideWeek: boolean;
}

export interface CalendarInput {
  months: MonthInput[];
  weekdays: string[];
  daysPerWeek: number;
  leap: LeapRule | null;
  present: CalendarDate;
}

// The editor's view of a month: the derived weeks come from the engine, not from the draft (a draft has no weeks yet).
export function weeksLabel(month: Pick<CalendarMonth, "outsideWeek" | "weeks" | "leftoverDays">): string {
  if (month.outsideWeek) return "Outside the week";
  const parts: string[] = [];
  if (month.weeks > 0) parts.push(`${month.weeks} ${month.weeks === 1 ? "week" : "weeks"}`);
  if (month.leftoverDays > 0) parts.push(`${month.leftoverDays} ${month.leftoverDays === 1 ? "day" : "days"}`);
  return parts.length > 0 ? parts.join(" and ") : "No days";
}

// The weeks a draft month would have, derived the same way the engine derives them (length over week length).
export function draftWeeks(days: number, daysPerWeek: number): { weeks: number; leftoverDays: number } {
  if (!Number.isFinite(days) || !Number.isFinite(daysPerWeek) || daysPerWeek < 1 || days < 0) {
    return { weeks: 0, leftoverDays: 0 };
  }
  return { weeks: Math.floor(days / daysPerWeek), leftoverDays: days % daysPerWeek };
}

// Weekday names typed as a comma-separated list. Empty text means no names; each entry is trimmed, so a blank entry
// stays blank and the engine refuses it with its own message.
export function parseWeekdays(text: string): string[] {
  if (text.trim() === "") return [];
  return text.split(",").map((name) => name.trim());
}

export function formatWeekdays(names: string[]): string {
  return names.join(", ");
}

// The calendar a draft would save, as the Settings editor shows it for the calendar on (the list of months in order).
export function draftFromCalendar(calendar: Calendar): CalendarInput {
  return {
    months: calendar.months.map((m) => ({ name: m.name, days: m.days, outsideWeek: m.outsideWeek })),
    weekdays: [...calendar.weekdays],
    daysPerWeek: calendar.daysPerWeek,
    leap: calendar.leap ? { ...calendar.leap } : null,
    present: { ...calendar.present },
  };
}

// A new month for the editor: named by its place, a thirty-day length, inside the week.
export function newMonth(position: number): MonthInput {
  return { name: `Month ${position}`, days: 30, outsideWeek: false };
}

// Removing a month moves the present date and the leap rule's month back into range when they pointed past the end.
// The engine still checks the result; this only keeps the draft in step with the list.
export function withoutMonth(draft: CalendarInput, index: number): CalendarInput {
  const months = draft.months.filter((_, i) => i !== index);
  const count = Math.max(1, months.length);
  const present = draft.present.month > count ? { ...draft.present, month: count } : draft.present;
  const leap = draft.leap && draft.leap.month > count ? { ...draft.leap, month: count } : draft.leap;
  return { ...draft, months, present, leap };
}

// The month numbers a select can offer for a draft with this many months.
export function monthNumbers(count: number): number[] {
  return Array.from({ length: Math.max(1, count) }, (_, i) => i + 1);
}

// Dated renames (ADR 0026, ticket 07): "from this date, month 8 is called August". The engine checks every rename and
// refuses a bad one; the editor only shapes the draft it sends.
export type RenameKind = "month" | "weekday";

export interface DatedRename {
  id: number;
  kind: RenameKind;
  number: number;
  name: string;
  effective: CalendarDate;
  note: string | null;
}

export interface RenameInput {
  kind: RenameKind;
  number: number;
  name: string;
  effective: CalendarDate;
  note: string | null;
}

export interface RenameDraft {
  kind: RenameKind;
  number: string;
  name: string;
  year: string;
  month: string;
  day: string;
  note: string;
}

export function emptyRenameDraft(): RenameDraft {
  return { kind: "month", number: "1", name: "", year: "1", month: "1", day: "1", note: "" };
}

// The draft as the engine takes it. Blank text stays a value the engine refuses with its own message, so nothing is
// silently changed here; an empty note is sent as none.
export function renameFromDraft(draft: RenameDraft): RenameInput {
  const note = draft.note.trim();
  return {
    kind: draft.kind,
    number: Number(draft.number),
    name: draft.name,
    effective: { year: Number(draft.year), month: Number(draft.month), day: Number(draft.day) },
    note: note === "" ? null : note,
  };
}

// The date a rename takes effect on, in words: "year 60, month 1, day 1".
export function effectiveText(date: CalendarDate): string {
  return `year ${date.year}, month ${date.month}, day ${date.day}`;
}

// One line for the rename list: the thing renamed, its new name, and when. `current` is the calendar's own name.
export function describeRename(rename: DatedRename, current: string): string {
  const what = rename.kind === "month" ? `Month ${rename.number}` : `Weekday ${rename.number}`;
  const note = rename.note ? ` (${rename.note})` : "";
  return `${what} (${current}) is called ${rename.name} from ${effectiveText(rename.effective)}${note}`;
}

// The mean length of a year under the leap rule, to turn px per day into px per year (the Timeline's scale).
export function meanYearDays(calendar: Calendar): number {
  const normal = calendar.months.reduce((sum, m) => sum + m.days, 0);
  return normal + (calendar.leap ? calendar.leap.days / calendar.leap.every : 0);
}
