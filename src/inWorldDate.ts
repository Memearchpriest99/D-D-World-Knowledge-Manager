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
  | { kind: "yearsAgo"; years: number }
  // A month typed by its name: the engine accepts any name the month has had (ticket 07).
  | { kind: "named"; year: number | null; monthName: string; day: number | null; precision: DatePrecisionWord; about: boolean };

/** The card's date fields, as the DM types them. `year` and `day` are text so an empty field is distinguishable. */
export interface DateForm {
  precision: DatePrecisionWord;
  year: string;
  unknownYear: boolean;
  // The month picked from the current names, or null.
  month: number | null;
  // A month typed by any name it has had, instead of picking one (ticket 07). Blank when not typed.
  monthName: string;
  day: string;
  about: boolean;
}

export function emptyDateForm(): DateForm {
  return { precision: "day", year: "", unknownYear: false, month: null, monthName: "", day: "", about: false };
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
  // A year-precision date has no month, so a typed name is not read for it.
  const typed = form.precision === "year" ? "" : form.monthName.trim();
  if (typed !== "" && form.month !== null) {
    return { message: "Pick a month or type its name, not both." };
  }
  const hasMonth = form.month !== null || typed !== "";
  const day = form.precision === "day" ? parseWhole(form.day) : null;
  if (form.precision === "day" && (day === null || !hasMonth)) {
    return { message: "A day-precision date needs a month and a day." };
  }
  if (form.precision === "month" && !hasMonth) {
    return { message: "A month-precision date needs a month." };
  }
  if (typed !== "") {
    return {
      entry: { kind: "named", year, monthName: typed, day, precision: form.precision, about: form.about },
    };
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
    monthName: "",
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
  return (
    !form.unknownYear && form.year.trim() === "" && form.month === null && form.monthName.trim() === "" && form.day.trim() === ""
  );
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

/** A repeat as the engine returns and takes it: every N years, up to an optional end day (inclusive). */
export interface Repeat {
  everyYears: number;
  until: { year: number; month: number; day: number } | null;
}

/** The repeat controls as the DM types them. Text fields keep an empty field distinguishable. */
export interface RepeatForm {
  enabled: boolean;
  every: string;
  untilEnabled: boolean;
  untilYear: string;
  untilMonth: number | null;
  untilDay: string;
}

export function emptyRepeatForm(): RepeatForm {
  return { enabled: false, every: "1", untilEnabled: false, untilYear: "", untilMonth: null, untilDay: "" };
}

/** The form that shows a stored repeat, so editing starts from what is saved. */
export function repeatFormFrom(repeat: Repeat | null): RepeatForm {
  if (!repeat) return emptyRepeatForm();
  return {
    enabled: true,
    every: String(repeat.everyYears),
    untilEnabled: repeat.until !== null,
    untilYear: repeat.until ? String(repeat.until.year) : "",
    untilMonth: repeat.until ? repeat.until.month : null,
    untilDay: repeat.until ? String(repeat.until.day) : "",
  };
}

/** Builds the repeat from the form (null when the repeat is off), or the reason it cannot be sent. */
export function repeatFromForm(form: RepeatForm): { repeat: Repeat | null } | { message: string } {
  if (!form.enabled) return { repeat: null };
  const every = parseWhole(form.every);
  if (every === null || every < 1) {
    return { message: "Repeat every how many years? Type a whole number, one or more." };
  }
  if (!form.untilEnabled) return { repeat: { everyYears: every, until: null } };
  const year = parseWhole(form.untilYear);
  const day = parseWhole(form.untilDay);
  if (year === null || form.untilMonth === null || day === null) {
    return { message: "The repeat's end needs a year, a month and a day." };
  }
  return { repeat: { everyYears: every, until: { year, month: form.untilMonth, day } } };
}

/** The line that says what a repeat does, for the card. */
export function repeatSummary(repeat: Repeat | null, monthNames: string[] = []): string {
  if (!repeat) return "Does not repeat";
  const every = repeat.everyYears === 1 ? "every year" : `every ${repeat.everyYears} years`;
  if (!repeat.until) return `Repeats ${every}`;
  const { year, month, day } = repeat.until;
  const name = monthNames[month - 1] ?? String(month);
  return `Repeats ${every} until ${day} ${name} ${year}`;
}
