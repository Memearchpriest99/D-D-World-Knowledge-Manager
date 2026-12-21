import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { ErasSettings } from "./ErasSettings";
import { RenameSettings } from "./RenameSettings";
import { blockedRows, calendarRefusal, calendarRefusalText, type CalendarRefusal } from "./calendarBlock";
import { useLabelHighlight } from "./LabelHighlight";
import { readCalendar } from "./useCalendar";
import type { DatedNodeLike } from "./timelineAxis";
import {
  draftFromCalendar,
  draftWeeks,
  formatWeekdays,
  monthNumbers,
  newMonth,
  parseWeekdays,
  weeksLabel,
  withoutMonth,
  type Calendar,
  type CalendarInput,
  type CalendarPreset,
} from "./calendar";

const PRESETS: { preset: CalendarPreset; label: string }[] = [
  { preset: "earthStyle", label: "Earth-style" },
  { preset: "simple12x30", label: "Simple 12 x 30" },
  { preset: "blank", label: "Blank" },
];

// The Calendar section of Settings (ticket 01). A World without a calendar shows presets to start from; a World with one
// shows its months, week, leap rule and present date to edit. Saving goes through the World's write path, so it undoes.
// The engine refuses a calendar that does not hold together, and its reason is shown as it is.
export function CalendarSettings({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const [saved, setSaved] = useState<Calendar | null>(null);
  const [loaded, setLoaded] = useState(false);
  // A calendar that was turned off keeps its months, Eras and dates; it comes back with "Turn on calendar" (ticket 15).
  const [off, setOff] = useState(false);
  const [draft, setDraft] = useState<CalendarInput | null>(null);
  const [weekdayText, setWeekdayText] = useState("");
  const [error, setError] = useState("");
  // What a refused edit would break (ticket 08), with the Node titles from the dated list when it can name them.
  const [refusal, setRefusal] = useState<CalendarRefusal | null>(null);
  const [nodeTitles, setNodeTitles] = useState<Map<number, string>>(new Map());
  const { reportCalendar } = useLabelHighlight();

  // Forgets the last refusal here and on the canvas, Node list and Edge list.
  function clearRefusal() {
    setRefusal(null);
    reportCalendar(null);
  }

  // Shows a refused calendar command: its text, and the Nodes, Edges and Eras it blocks. The canvas, Node list and
  // Edge list mark the same blockers (ticket 14).
  function refuse(e: unknown) {
    const found = calendarRefusal(e);
    setError(calendarRefusalText(e));
    setRefusal(found);
    reportCalendar(found);
    if (found && found.nodeIds.length > 0) {
      invoke<DatedNodeLike[]>("list_dated", { worldPath })
        .then((dated) => setNodeTitles(new Map(dated.map((d) => [d.nodeId, d.title]))))
        .catch(() => setNodeTitles(new Map()));
    }
  }

  useEffect(() => {
    let current = true;
    Promise.all([readCalendar(worldPath), invoke<boolean>("calendar_is_off", { worldPath })])
      .then(([calendar, isOff]) => {
        if (!current) return;
        setSaved(calendar);
        setOff(isOff);
        setLoaded(true);
        if (calendar) {
          const next = draftFromCalendar(calendar);
          setDraft(next);
          setWeekdayText(formatWeekdays(next.weekdays));
        }
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

  function setPreset(preset: CalendarPreset) {
    setError("");
    clearRefusal();
    invoke<CalendarInput>("calendar_preset", { preset })
      .then((start) => {
        setDraft(start);
        setWeekdayText(formatWeekdays(start.weekdays));
      })
      .catch((e) => setError(String(e)));
  }

  async function save() {
    if (!draft) return;
    setError("");
    clearRefusal();
    const input = { ...draft, weekdays: parseWeekdays(weekdayText) };
    try {
      const calendar = await mutate<Calendar>("save_calendar", { input });
      setSaved(calendar);
      setDraft(draftFromCalendar(calendar));
      setWeekdayText(formatWeekdays(calendar.weekdays));
    } catch (e) {
      refuse(e);
    }
  }

  // Turning off is always allowed (ticket 15): the months, Eras and dates are kept and hidden until it is turned on.
  async function turnOff() {
    setError("");
    clearRefusal();
    try {
      await mutate("turn_off_calendar");
      setSaved(null);
      setDraft(null);
      setWeekdayText("");
      setOff(true);
    } catch (e) {
      refuse(e);
    }
  }

  async function turnOn() {
    setError("");
    clearRefusal();
    try {
      const calendar = await mutate<Calendar>("turn_on_calendar");
      setOff(false);
      setSaved(calendar);
      setDraft(draftFromCalendar(calendar));
      setWeekdayText(formatWeekdays(calendar.weekdays));
    } catch (e) {
      refuse(e);
    }
  }

  if (!loaded) return <p className="muted">Reading the calendar.</p>;

  if (!draft && off) {
    return (
      <div className="calendar-settings">
        <p className="muted">
          The calendar is off. Its months, Eras and dates are kept, and every date is hidden until it is turned on.
        </p>
        <div className="calendar-actions">
          <button type="button" onClick={turnOn}>
            Turn on calendar
          </button>
        </div>
        {error && <p role="alert">{error}</p>}
      </div>
    );
  }

  if (!draft) {
    return (
      <div className="calendar-settings">
        <p className="muted">This World has no calendar. Its history has no dates until one is set.</p>
        <p>Start a calendar from a preset:</p>
        <div role="group" aria-label="Calendar presets" className="calendar-presets">
          {PRESETS.map(({ preset, label }) => (
            <button key={preset} type="button" onClick={() => setPreset(preset)}>
              {label}
            </button>
          ))}
        </div>
        {error && <p role="alert">{error}</p>}
      </div>
    );
  }

  const months = draft.months;
  const update = (next: CalendarInput) => setDraft(next);

  return (
    <div className="calendar-settings">
      <fieldset>
        <legend>Months</legend>
        <ol className="calendar-months">
          {months.map((month, index) => {
            const number = index + 1;
            const { weeks, leftoverDays } = draftWeeks(month.days, draft.daysPerWeek);
            return (
              <li key={number}>
                <label>
                  Name of month {number}
                  <input
                    type="text"
                    value={month.name}
                    onChange={(e) => update({ ...draft, months: months.map((m, i) => (i === index ? { ...m, name: e.target.value } : m)) })}
                  />
                </label>
                <label>
                  Days in month {number}
                  <input
                    type="number"
                    min={0}
                    value={month.days}
                    onChange={(e) =>
                      update({ ...draft, months: months.map((m, i) => (i === index ? { ...m, days: Number(e.target.value) } : m)) })
                    }
                  />
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={month.outsideWeek}
                    onChange={(e) =>
                      update({ ...draft, months: months.map((m, i) => (i === index ? { ...m, outsideWeek: e.target.checked } : m)) })
                    }
                  />
                  Outside the week
                </label>
                <span className="muted">{weeksLabel({ outsideWeek: month.outsideWeek, weeks, leftoverDays })}</span>
                <button type="button" onClick={() => update(withoutMonth(draft, index))} disabled={months.length === 1}>
                  Remove month {number}
                </button>
              </li>
            );
          })}
        </ol>
        <button type="button" onClick={() => update({ ...draft, months: [...months, newMonth(months.length + 1)] })}>
          Add month
        </button>
      </fieldset>

      <fieldset>
        <legend>Week</legend>
        <label>
          Days in the week
          <input
            type="number"
            min={1}
            value={draft.daysPerWeek}
            onChange={(e) => update({ ...draft, daysPerWeek: Number(e.target.value) })}
          />
        </label>
        <label>
          Weekday names
          <input type="text" value={weekdayText} onChange={(e) => setWeekdayText(e.target.value)} />
        </label>
        <p className="muted">Comma-separated, one for each day of the week. Leave empty to name no days.</p>
      </fieldset>

      <fieldset>
        <legend>Leap rule</legend>
        <label>
          <input
            type="checkbox"
            checked={draft.leap !== null}
            onChange={(e) =>
              update({ ...draft, leap: e.target.checked ? { every: 4, month: 1, days: 1 } : null })
            }
          />
          Use a leap rule
        </label>
        {draft.leap && (
          <>
            <label>
              Every how many years
              <input
                type="number"
                min={1}
                value={draft.leap.every}
                onChange={(e) => update({ ...draft, leap: { ...draft.leap!, every: Number(e.target.value) } })}
              />
            </label>
            <label>
              Month that gains days
              <select
                value={draft.leap.month}
                onChange={(e) => update({ ...draft, leap: { ...draft.leap!, month: Number(e.target.value) } })}
              >
                {monthNumbers(months.length).map((n) => (
                  <option key={n} value={n}>
                    {months[n - 1]?.name || `Month ${n}`}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Extra days
              <input
                type="number"
                min={1}
                value={draft.leap.days}
                onChange={(e) => update({ ...draft, leap: { ...draft.leap!, days: Number(e.target.value) } })}
              />
            </label>
          </>
        )}
      </fieldset>

      <fieldset>
        <legend>Present date</legend>
        <label>
          Year
          <input
            type="number"
            value={draft.present.year}
            onChange={(e) => update({ ...draft, present: { ...draft.present, year: Number(e.target.value) } })}
          />
        </label>
        <label>
          Month
          <select
            value={draft.present.month}
            onChange={(e) => update({ ...draft, present: { ...draft.present, month: Number(e.target.value) } })}
          >
            {monthNumbers(months.length).map((n) => (
              <option key={n} value={n}>
                {months[n - 1]?.name || `Month ${n}`}
              </option>
            ))}
          </select>
        </label>
        <label>
          Day
          <input
            type="number"
            min={1}
            value={draft.present.day}
            onChange={(e) => update({ ...draft, present: { ...draft.present, day: Number(e.target.value) } })}
          />
        </label>
      </fieldset>

      <div className="calendar-actions">
        <button type="button" onClick={save}>
          {saved ? "Save calendar" : "Turn on calendar"}
        </button>
        {saved && (
          <button type="button" onClick={turnOff}>
            Turn off calendar
          </button>
        )}
      </div>
      {saved && <ErasSettings worldPath={worldPath} />}
      {saved && <RenameSettings worldPath={worldPath} />}
      {error && <p role="alert">{error}</p>}
      {refusal && blockedRows(refusal, nodeTitles).length > 0 && (
        <ul aria-label="Blocked by this calendar change" className="calendar-blocked">
          {blockedRows(refusal, nodeTitles).map((row) => (
            <li key={row.key}>{row.text}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
