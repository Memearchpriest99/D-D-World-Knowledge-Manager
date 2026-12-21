import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useCalendar } from "./useCalendar";
import type { NodeData } from "./Nodes";
import { CardSection } from "./CardSection";
import { useWorldRevision } from "./WorldRevision";
import {
  dateFieldDisplay,
  entryFromForm,
  formFromDate,
  emptyDateForm,
  emptyRepeatForm,
  parseYearsAgo,
  repeatFormFrom,
  repeatFromForm,
  repeatSummary,
  yearsAgoEntry,
  type DateEntry,
  type DateForm,
  type DatedView,
  type DatePrecisionWord,
  type Repeat,
  type RepeatForm,
} from "./inWorldDate";

// The In-world date section of an index card (ADR 0026). Shown only when the World has a calendar and the Node
// carries the Event or Period Label. An Event has one date; a Period has a start and an optional end (empty end
// means ongoing). Each save is one write through the shared write path, so it is one undo step. The engine checks
// the calendar and produces the display text.

interface NodeDates {
  nodeId: number;
  start: DatedView | null;
  end: DatedView | null;
  repeat: Repeat | null;
}

export function InWorldDateSection({
  node,
  worldPath,
}: {
  node: NodeData;
  worldPath: string;
}) {
  const { revision, mutate } = useWorldRevision();
  const [open, setOpen] = useState(true);
  const calendar = useCalendar(worldPath);
  const [dates, setDates] = useState<NodeDates | null>(null);
  const [startForm, setStartForm] = useState<DateForm>(emptyDateForm());
  const [endForm, setEndForm] = useState<DateForm>(emptyDateForm());
  const [yearsText, setYearsText] = useState("");
  const [repeatForm, setRepeatForm] = useState<RepeatForm>(emptyRepeatForm());
  const [error, setError] = useState("");

  const isPeriod = node.labels.some((l) => l.name.toLowerCase() === "period");
  const isDatable = isPeriod || node.labels.some((l) => l.name.toLowerCase() === "event");

  useEffect(() => {
    if (!isDatable) return;
    let current = true;
    invoke<NodeDates>("node_dates", { worldPath, nodeId: node.id }).then((d) => {
      if (current) setDates(d);
    });
    return () => {
      current = false;
    };
  }, [worldPath, revision, node.id, isDatable]);

  // Editing starts from what is saved each time the stored dates change.
  useEffect(() => {
    setStartForm(formFromDate(dates?.start?.date ?? null));
    setEndForm(formFromDate(dates?.end?.date ?? null));
    setRepeatForm(repeatFormFrom(dates?.repeat ?? null));
  }, [dates]);

  if (!isDatable || !calendar) return null;

  async function save(start: DateEntry | null, end: DateEntry | null): Promise<boolean> {
    try {
      const saved = await mutate<NodeDates>("set_node_dates", { nodeId: node.id, start, end });
      setDates(saved);
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function saveForms() {
    const start = entryFromForm(startForm);
    if ("message" in start) return setError(start.message);
    let end: DateEntry | null = null;
    if (isPeriod && endIsFilled(endForm)) {
      const parsed = entryFromForm(endForm);
      if ("message" in parsed) return setError(parsed.message);
      end = parsed.entry;
    }
    await save(start.entry, end);
  }

  async function saveRepeat() {
    const parsed = repeatFromForm(repeatForm);
    if ("message" in parsed) return setError(parsed.message);
    try {
      const saved = await mutate<NodeDates>("set_node_repeat", { nodeId: node.id, repeat: parsed.repeat });
      setDates(saved);
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  async function useYearsAgo() {
    const years = parseYearsAgo(yearsText);
    if (years === null) return setError("Type a whole number of years, such as 3,000.");
    if (await save(yearsAgoEntry(years), null)) setYearsText("");
  }

  const groups: { key: string; label: string; form: DateForm; set: (f: DateForm) => void }[] = isPeriod
    ? [
        { key: "start", label: "Start", form: startForm, set: setStartForm },
        { key: "end", label: "End (leave empty if ongoing)", form: endForm, set: setEndForm },
      ]
    : [{ key: "date", label: "Date", form: startForm, set: setStartForm }];

  return (
    <CardSection id="in-world-date" title="In-world date" open={open} onToggle={() => setOpen(!open)}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void saveForms();
        }}
      >
        <p>
          {dateFieldDisplay(dates?.start ?? null)}
          {isPeriod && dates?.start && <> to {dates.end ? dates.end.display : "ongoing"}</>}
        </p>
        {groups.map((group) => (
          <DateGroup
            key={group.key}
            id={`in-world-${group.key}`}
            label={group.label}
            form={group.form}
            months={calendar.months}
            onChange={group.set}
          />
        ))}
        <button type="submit">Save date</button>{" "}
        {dates?.start && (
          <button type="button" onClick={() => void save(null, null)}>
            Remove date
          </button>
        )}
        <div>
          <label>
            Years ago
            <input
              type="text"
              inputMode="numeric"
              value={yearsText}
              placeholder="3,000"
              onChange={(e) => setYearsText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void useYearsAgo();
                }
              }}
            />
          </label>{" "}
          <button type="button" onClick={() => void useYearsAgo()}>
            Set from years ago
          </button>
        </div>
        {dates?.start && (
          <fieldset id="in-world-repeat">
            <legend>Repeat</legend>
            <p>{repeatSummary(dates.repeat, calendar.months.map((m) => m.name))}</p>
            <label>
              <input
                type="checkbox"
                checked={repeatForm.enabled}
                onChange={(e) => setRepeatForm({ ...repeatForm, enabled: e.target.checked })}
              />{" "}
              Repeats
            </label>{" "}
            <label>
              Every (years){" "}
              <input
                id="in-world-repeat-every"
                type="text"
                inputMode="numeric"
                value={repeatForm.every}
                disabled={!repeatForm.enabled}
                onChange={(e) => setRepeatForm({ ...repeatForm, every: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void saveRepeat();
                  }
                }}
              />
            </label>{" "}
            <label>
              <input
                type="checkbox"
                checked={repeatForm.untilEnabled}
                disabled={!repeatForm.enabled}
                onChange={(e) => setRepeatForm({ ...repeatForm, untilEnabled: e.target.checked })}
              />{" "}
              Ends on
            </label>{" "}
            <label>
              Year{" "}
              <input
                type="text"
                inputMode="numeric"
                value={repeatForm.untilYear}
                disabled={!repeatForm.enabled || !repeatForm.untilEnabled}
                onChange={(e) => setRepeatForm({ ...repeatForm, untilYear: e.target.value })}
              />
            </label>{" "}
            <label>
              Month{" "}
              <select
                value={repeatForm.untilMonth ?? ""}
                disabled={!repeatForm.enabled || !repeatForm.untilEnabled}
                onChange={(e) =>
                  setRepeatForm({
                    ...repeatForm,
                    untilMonth: e.target.value === "" ? null : Number(e.target.value),
                  })
                }
              >
                <option value="">Choose</option>
                {calendar.months.map((m) => (
                  <option key={m.number} value={m.number}>
                    {m.name}
                  </option>
                ))}
              </select>
            </label>{" "}
            <label>
              Day{" "}
              <input
                type="text"
                inputMode="numeric"
                value={repeatForm.untilDay}
                disabled={!repeatForm.enabled || !repeatForm.untilEnabled}
                onChange={(e) => setRepeatForm({ ...repeatForm, untilDay: e.target.value })}
              />
            </label>{" "}
            <button type="button" onClick={() => void saveRepeat()}>
              Save repeat
            </button>
          </fieldset>
        )}
        {error && <p role="alert">{error}</p>}
      </form>
    </CardSection>
  );
}

function endIsFilled(form: DateForm): boolean {
  return form.unknownYear || form.year.trim() !== "" || form.month !== null;
}

export function DateGroup({
  id,
  label,
  form,
  months,
  onChange,
}: {
  id: string;
  label: string;
  form: DateForm;
  months: { number: number; name: string }[];
  onChange: (form: DateForm) => void;
}) {
  const set = (patch: Partial<DateForm>) => onChange({ ...form, ...patch });
  return (
    <fieldset>
      <legend>{label}</legend>
      <label>
        Precision{" "}
        <select value={form.precision} onChange={(e) => set({ precision: e.target.value as DatePrecisionWord })}>
          <option value="day">Day</option>
          <option value="month">Month</option>
          <option value="year">Year</option>
        </select>
      </label>{" "}
      <label>
        Year{" "}
        <input
          id={`${id}-year`}
          type="text"
          inputMode="numeric"
          value={form.year}
          disabled={form.unknownYear}
          onChange={(e) => set({ year: e.target.value })}
        />
      </label>{" "}
      <label>
        <input type="checkbox" checked={form.unknownYear} onChange={(e) => set({ unknownYear: e.target.checked })} />{" "}
        Year unknown
      </label>{" "}
      {form.precision !== "year" && (
        <label>
          Month{" "}
          <select value={form.month ?? ""} onChange={(e) => set({ month: e.target.value === "" ? null : Number(e.target.value) })}>
            <option value="">Choose</option>
            {months.map((m) => (
              <option key={m.number} value={m.number}>
                {m.name}
              </option>
            ))}
          </select>
        </label>
      )}{" "}
      {form.precision !== "year" && (
        <label>
          Or type the month name{" "}
          <input
            id={`${id}-month-name`}
            type="text"
            value={form.monthName}
            onChange={(e) => set({ monthName: e.target.value })}
          />
        </label>
      )}{" "}
      {form.precision === "day" && (
        <label>
          Day{" "}
          <input type="text" inputMode="numeric" value={form.day} onChange={(e) => set({ day: e.target.value })} />
        </label>
      )}{" "}
      <label>
        <input type="checkbox" checked={form.about} onChange={(e) => set({ about: e.target.checked })} /> About
      </label>
    </fieldset>
  );
}
