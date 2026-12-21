import { useEffect, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import {
  describeRename,
  emptyRenameDraft,
  monthNumbers,
  renameFromDraft,
  type Calendar,
  type DatedRename,
  type RenameDraft,
  type RenameKind,
} from "./calendar";

// The dated renames part of the Calendar section (ticket 07): "from this date, month 8 is called August". A date shows
// the name in force on it; the engine refuses a rename that clashes or points nowhere, and its reason is shown as it
// is. Every control is a native form control, so the list and the form work from the keyboard: Enter in the name
// field adds the rename, and each Remove button is in the tab order.
export function RenameSettings({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const [renames, setRenames] = useState<DatedRename[]>([]);
  const [calendar, setCalendar] = useState<Calendar | null>(null);
  const [draft, setDraft] = useState<RenameDraft>(emptyRenameDraft);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    Promise.all([
      invoke<DatedRename[]>("list_calendar_renames", { worldPath }),
      invoke<Calendar | null>("read_calendar", { worldPath }),
    ])
      .then(([list, read]) => {
        if (!current) return;
        setRenames(list);
        setCalendar(read);
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

  // The name the calendar gives a month or weekday on its own, before any rename.
  function ownName(kind: RenameKind, number: number): string {
    if (!calendar) return "";
    if (kind === "month") return calendar.months[number - 1]?.name ?? "";
    return calendar.weekdays[number - 1] ?? "";
  }

  const numbers: number[] =
    draft.kind === "month"
      ? monthNumbers(calendar?.months.length ?? 1)
      : Array.from({ length: calendar?.weekdays.length ?? 0 }, (_, i) => i + 1);

  function update(change: Partial<RenameDraft>) {
    setDraft({ ...draft, ...change });
  }

  async function add(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      await mutate<DatedRename>("add_calendar_rename", { input: renameFromDraft(draft) });
      setDraft({ ...emptyRenameDraft(), kind: draft.kind });
    } catch (e) {
      setError(String(e));
    }
  }

  async function remove(rename: DatedRename) {
    setError("");
    try {
      await mutate<void>("delete_calendar_rename", { id: rename.id });
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <fieldset className="rename-settings">
      <legend>Dated renames</legend>
      <p className="muted">
        From a date, a month or weekday is called something new. A date shows the name in force on it; stored dates never change.
      </p>
      {renames.length === 0 ? (
        <p className="muted">No renames yet.</p>
      ) : (
        <ul className="rename-list">
          {renames.map((rename) => (
            <li key={rename.id}>
              <span>{describeRename(rename, ownName(rename.kind, rename.number))}</span>{" "}
              <button type="button" onClick={() => remove(rename)} aria-label={`Remove the rename to ${rename.name}`}>
                Remove
              </button>
            </li>
          ))}
        </ul>
      )}
      <form onSubmit={add} className="rename-form">
        <label>
          Renames a
          <select value={draft.kind} onChange={(e) => update({ kind: e.target.value as RenameKind, number: "1" })}>
            <option value="month">Month</option>
            <option value="weekday">Weekday</option>
          </select>
        </label>
        <label>
          {draft.kind === "month" ? "Month" : "Weekday"} number
          <select value={draft.number} onChange={(e) => update({ number: e.target.value })}>
            {numbers.map((n) => (
              <option key={n} value={n}>
                {n} ({ownName(draft.kind, n) || "unnamed"})
              </option>
            ))}
          </select>
        </label>
        <label>
          New name
          <input type="text" value={draft.name} onChange={(e) => update({ name: e.target.value })} />
        </label>
        <label>
          Takes effect in year
          <input type="number" value={draft.year} onChange={(e) => update({ year: e.target.value })} />
        </label>
        <label>
          Month
          <select value={draft.month} onChange={(e) => update({ month: e.target.value })}>
            {monthNumbers(calendar?.months.length ?? 1).map((n) => (
              <option key={n} value={n}>
                {calendar?.months[n - 1]?.name || `Month ${n}`}
              </option>
            ))}
          </select>
        </label>
        <label>
          Day
          <input type="number" min={1} value={draft.day} onChange={(e) => update({ day: e.target.value })} />
        </label>
        <label>
          Note (optional)
          <input type="text" value={draft.note} onChange={(e) => update({ note: e.target.value })} />
        </label>
        <button type="submit">Add rename</button>
      </form>
      {error && <p role="alert">{error}</p>}
    </fieldset>
  );
}
