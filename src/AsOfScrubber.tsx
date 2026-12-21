// The "as of a date" scrubber for Graph and Tree mode (ADR 0031). Off by default; shown only when the World has a
// calendar. Every control is a native form control or button, so the keyboard reaches all of them.
import type { Calendar } from "./calendar";
import { presentAsOf, stepMonth, type AsOfDate, type AsOfPreference } from "./asOf";

export function AsOfScrubber({
  calendar,
  date,
  onDate,
  preference,
  onPreference,
}: {
  calendar: Calendar;
  date: AsOfDate | null;
  onDate: (date: AsOfDate | null) => void;
  preference: AsOfPreference;
  onPreference: (preference: AsOfPreference) => void;
}) {
  const monthIndex = date ? calendar.months.findIndex((m) => m.number === date.month) : -1;
  const month = monthIndex >= 0 ? calendar.months[monthIndex] : null;

  return (
    <div role="group" aria-label="As of a date" className="as-of-scrubber">
      <label>
        <input
          type="checkbox"
          checked={date !== null}
          onChange={(ev) => onDate(ev.target.checked ? presentAsOf(calendar) : null)}
        />
        As of a date
      </label>
      {date && (
        <>
          <button type="button" aria-label="Earlier month" onClick={() => onDate(stepMonth(calendar, date, -1))}>
            &lsaquo; Earlier
          </button>
          <label>
            Year
            <input
              type="number"
              step={1}
              value={date.year}
              onChange={(ev) => {
                const year = Number.parseInt(ev.target.value, 10);
                if (!Number.isNaN(year)) onDate({ ...date, year });
              }}
            />
          </label>
          <label>
            Month
            <select
              value={date.month}
              onChange={(ev) => {
                const next = calendar.months.find((m) => m.number === Number(ev.target.value));
                if (next) onDate({ ...date, month: next.number, day: Math.min(date.day, next.days) });
              }}
            >
              {calendar.months.map((m) => (
                <option key={m.number} value={m.number}>
                  {m.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            Day
            <input
              type="number"
              min={1}
              max={month?.days ?? 31}
              step={1}
              value={date.day}
              onChange={(ev) => {
                const day = Number.parseInt(ev.target.value, 10);
                if (!Number.isNaN(day) && day >= 1 && day <= (month?.days ?? 31)) onDate({ ...date, day });
              }}
            />
          </label>
          <button type="button" aria-label="Later month" onClick={() => onDate(stepMonth(calendar, date, 1))}>
            Later &rsaquo;
          </button>
          <fieldset className="as-of-preference">
            <legend>Outside the date</legend>
            <label>
              <input type="radio" name="as-of-preference" checked={preference === "hidden"} onChange={() => onPreference("hidden")} />
              Hidden
            </label>
            <label>
              <input type="radio" name="as-of-preference" checked={preference === "ghosted"} onChange={() => onPreference("ghosted")} />
              Ghosted (dashed and faded)
            </label>
          </fieldset>
        </>
      )}
    </div>
  );
}
