// In-world date entry and display (ADR 0026, ticket 03). Pure: no DOM, no Tauri. The engine checks the calendar
// (month range, day in month, end after start) and produces the display text; this module only reads what the DM
// typed into the shape the engine takes.

export type DatePrecisionWord = "day" | "month" | "year";

/** A stored date as the engine returns it. `year` is null when the year is unknown. */
export interface InWorldDate {
  year: number | null;
  month: number | null;
  day: number | null;
  precision: DatePrecisionWord;
  about: boolean;
}

export interface DatedView {
  date: InWorldDate;
  display: string;
}

/** A date as the DM entered it, in the engine's shape (`kind` picks the form). */
export type DateEntry =
  | { kind: "exact"; year: number | null; month: number | null; day: number | null; precision: DatePrecisionWord; about: boolean }
  | { kind: "yearsAgo"; years: number };

/** The card's date fields, as the DM types them. `year` and `day` are text so an empty field is distinguishable. */
export interface DateForm {
  precision: DatePrecisionWord;
  year: string;
  unknownYear: boolean;
  month: number | null;
  day: string;
  about: boolean;
}

export function emptyDateForm(): DateForm {
  return { precision: "day", year: "", unknownYear: false, month: null, day: "", about: false };
}

/** Reads "3000", "3,000", "3,000 years ago" or "about 3,000 years ago" as a count of years; null otherwise. */
export function parseYearsAgo(text: string): number | null {
  const match = /^\s*(?:about\s+)?([\d,]+)\s*(?:years?\s+ago)?\s*$/i.exec(text);
  if (!match) return null;
  const years = Number(match[1].replace(/,/g, ""));
  return Number.isSafeInteger(years) ? years : null;
}

export function yearsAgoEntry(years: number): DateEntry {
  return { kind: "yearsAgo", years };
}

/** Builds the entry from the form, or returns the reason it cannot be sent. Calendar rules are left to the engine. */
export function entryFromForm(form: DateForm): { entry: DateEntry } | { message: string } {
  const year = form.unknownYear ? null : parseWhole(form.year);
  if (!form.unknownYear && year === null) {
    return { message: "Type the year as a whole number, or mark the year unknown." };
  }
  if (form.precision === "year" && year === null) {
    return { message: "A year-precision date needs a year." };
  }
  const day = form.precision === "day" ? parseWhole(form.day) : null;
  if (form.precision === "day" && (day === null || form.month === null)) {
    return { message: "A day-precision date needs a month and a day." };
  }
  if (form.precision === "month" && form.month === null) {
    return { message: "A month-precision date needs a month." };
  }
  return {
    entry: {
      kind: "exact",
      year,
      month: form.precision === "year" ? null : form.month,
      day,
      precision: form.precision,
      about: form.about,
    },
  };
}

/** The form that shows a stored date, so editing starts from what is saved. */
export function formFromDate(date: InWorldDate | null): DateForm {
  if (!date) return emptyDateForm();
  return {
    precision: date.precision,
    year: date.year === null ? "" : String(date.year),
    unknownYear: date.year === null,
    month: date.month,
    day: date.day === null ? "" : String(date.day),
    about: date.about,
  };
}

/** The text the card shows for a stored date, or that there is none. */
export function dateFieldDisplay(view: DatedView | null): string {
  return view ? view.display : "No date set";
}

/** A form with nothing typed in it: that date is left out rather than sent. */
export function isBlankDateForm(form: DateForm): boolean {
  return !form.unknownYear && form.year.trim() === "" && form.month === null && form.day.trim() === "";
}

type Parsed = { entry: DateEntry | null } | { message: string };

function parseOptional(form: DateForm, label: string): Parsed {
  if (isBlankDateForm(form)) return { entry: null };
  const parsed = entryFromForm(form);
  return "message" in parsed ? { message: `${label}: ${parsed.message}` } : { entry: parsed.entry };
}

/** Builds the since and until entries from the two forms. A blank form means no date for that side. */
export function edgeDateEntries(
  since: DateForm,
  until: DateForm,
): { entries: { since: DateEntry | null; until: DateEntry | null } } | { message: string } {
  const start = parseOptional(since, "Since");
  if ("message" in start) return start;
  const end = parseOptional(until, "Until");
  if ("message" in end) return end;
  return { entries: { since: start.entry, until: end.entry } };
}

function parseWhole(text: string): number | null {
  const trimmed = text.trim();
  return /^-?\d+$/.test(trimmed) ? Number(trimmed) : null;
}
