// The Eras and Epochs editor (ADR 0026, ticket 02): the wire shapes the engine sends, the drafts the editor holds, and
// the small rules the editor applies before it sends a list. Pure logic: no React, no invoke, so node --test can pin
// it. The engine owns every rule that refuses an Era list; the editor only shapes what it sends.
import type { CalendarDate } from "./calendar";

export type NotationKind = "after" | "before";

export interface Epoch {
  beforeLabel: string;
  afterLabel: string;
  yearZero: boolean;
}

// An Era as the engine saves it. The first Era has no start and no Epoch.
export interface Era {
  position: number;
  name: string;
  start: CalendarDate | null;
  epoch: Epoch | null;
  primary: NotationKind;
  hook: string | null;
  secret: boolean;
  dmSecret: string | null;
}

// What the editor holds for one Era row. Text fields stay text until they are sent, so a half-typed number is kept.
export interface EraDraft {
  position: number | null;
  name: string;
  year: string;
  month: string;
  day: string;
  epoch: boolean;
  beforeLabel: string;
  afterLabel: string;
  yearZero: boolean;
  primary: NotationKind;
  hook: string;
  secret: boolean;
  dmSecret: string;
}

// The shape the engine takes for one Era (EraInput).
export interface EraPayload {
  name: string;
  start: { year: number; month: number | null; day: number | null } | null;
  epoch: { beforeLabel: string | null; afterLabel: string | null; yearZero: boolean } | null;
  primary: NotationKind;
  hook: string | null;
  secret: boolean;
  dmSecret: string | null;
}

// Text left blank is sent as null, so the engine stores no hook or DM Secret.
function blankToNull(text: string): string | null {
  return text.trim() === "" ? null : text;
}

// A whole number as typed, or null when the text is not one. A year may be negative.
export function parseWhole(text: string): number | null {
  const trimmed = text.trim();
  return /^-?\d+$/.test(trimmed) ? Number(trimmed) : null;
}

export function draftsFromEras(eras: Era[]): EraDraft[] {
  return eras.map((era) => ({
    position: era.position,
    name: era.name,
    year: era.start ? String(era.start.year) : "",
    month: era.start ? String(era.start.month) : "",
    day: era.start ? String(era.start.day) : "",
    epoch: era.epoch !== null,
    beforeLabel: era.epoch?.beforeLabel ?? "",
    afterLabel: era.epoch?.afterLabel ?? "",
    yearZero: era.epoch?.yearZero ?? false,
    primary: era.primary,
    hook: era.hook ?? "",
    secret: era.secret,
    dmSecret: era.dmSecret ?? "",
  }));
}

// A new Era row, named by its place. It is dated by typing a year.
export function newEraDraft(position: number): EraDraft {
  return {
    position: null,
    name: `Era ${position}`,
    year: "",
    month: "",
    day: "",
    epoch: false,
    beforeLabel: "",
    afterLabel: "",
    yearZero: false,
    primary: "after",
    hook: "",
    secret: false,
    dmSecret: "",
  };
}

// The list the engine receives. The first row is open at the start, so its start and Epoch are never sent. A blank
// label is sent as null, so the engine gives the default (BE1, AE1 ...). A blank year is sent as no start, which the
// engine refuses with its own message.
export function draftsToInput(drafts: EraDraft[]): EraPayload[] {
  return drafts.map((draft, index) => {
    const year = parseWhole(draft.year);
    const month = parseWhole(draft.month);
    const day = parseWhole(draft.day);
    const first = index === 0;
    return {
      name: draft.name,
      start: first || year === null ? null : { year, month, day },
      epoch:
        first || !draft.epoch
          ? null
          : {
              beforeLabel: draft.beforeLabel.trim() === "" ? null : draft.beforeLabel,
              afterLabel: draft.afterLabel.trim() === "" ? null : draft.afterLabel,
              yearZero: draft.yearZero,
            },
      primary: draft.primary,
      hook: blankToNull(draft.hook),
      secret: draft.secret,
      dmSecret: blankToNull(draft.dmSecret),
    };
  });
}

// The drafts without the Era at `index`. The engine hands its span to the Era before it when it is saved.
export function withoutEra(drafts: EraDraft[], index: number): EraDraft[] {
  return drafts.filter((_, i) => i !== index);
}
