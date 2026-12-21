import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Calendar } from "./calendar";
import { useWorldRevision } from "./WorldRevision";
import { DateGroup } from "./InWorldDateSection";
import { emptyDateForm, edgeDateEntries, formFromDate, type DateEntry, type DateForm } from "./inWorldDate";
import { timeStateWarningText, type EdgeDates as EdgeDatesView } from "./edgeDates";

// The since and until fields of an Edge (ADR 0026, ticket 06). Shown only when the World has a calendar, and kept
// apart from the Node's own date. The engine checks the calendar and the order of the two dates; a Time State that
// disagrees with the until shows a gentle warning and changes nothing.
// The calendar is read once by the Edges section and passed in: reading it here would send one request per Edge, and
// a Node with hundreds of Edges would flood the shell and starve the canvas's own answers.
export function EdgeDateFields({ edgeId, worldPath, calendar }: { edgeId: number; worldPath: string; calendar: Calendar | null }) {
  const { revision, mutate } = useWorldRevision();
  const [dates, setDates] = useState<EdgeDatesView | null>(null);
  const [sinceForm, setSinceForm] = useState<DateForm>(emptyDateForm());
  const [untilForm, setUntilForm] = useState<DateForm>(emptyDateForm());
  const [error, setError] = useState("");

  const hasCalendar = calendar !== null;
  useEffect(() => {
    if (!hasCalendar) {
      setDates(null);
      return;
    }
    let current = true;
    invoke<EdgeDatesView>("edge_dates", { worldPath, edgeId }).then((d) => {
      if (current) setDates(d);
    });
    return () => {
      current = false;
    };
  }, [worldPath, revision, edgeId, hasCalendar]);

  // Editing starts from what is saved each time the stored dates change.
  useEffect(() => {
    setSinceForm(formFromDate(dates?.since?.date ?? null));
    setUntilForm(formFromDate(dates?.until?.date ?? null));
  }, [dates]);

  if (!calendar) return null;

  async function save(since: DateEntry | null, until: DateEntry | null): Promise<boolean> {
    try {
      const saved = await mutate<EdgeDatesView>("set_edge_dates", { edgeId, since, until });
      setDates(saved);
      setError("");
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function saveForms() {
    const built = edgeDateEntries(sinceForm, untilForm);
    if ("message" in built) return setError(built.message);
    await save(built.entries.since, built.entries.until);
  }

  const warning = timeStateWarningText(dates);

  return (
    <>
    {warning && <p role="status" className="edge-date-warning">{warning}</p>}
    <details className="edge-dates">
      <summary>Dates</summary>
      <p>
        Since: {dates?.since ? dates.since.display : "No date set"}; until:{" "}
        {dates?.until ? dates.until.display : "No date set"}
      </p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void saveForms();
        }}
      >
        <DateGroup
          id={`edge-${edgeId}-since`}
          label="Since"
          form={sinceForm}
          months={calendar.months}
          onChange={setSinceForm}
        />
        <DateGroup
          id={`edge-${edgeId}-until`}
          label="Until"
          form={untilForm}
          months={calendar.months}
          onChange={setUntilForm}
        />
        <button type="submit">Save dates</button>{" "}
        <button
          type="button"
          disabled={!dates?.since && !dates?.until}
          onClick={() => {
            setSinceForm(emptyDateForm());
            setUntilForm(emptyDateForm());
            void save(null, null);
          }}
        >
          Clear dates
        </button>
      </form>
      {error && <p role="alert">{error}</p>}
    </details>
    </>
  );
}
