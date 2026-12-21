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
