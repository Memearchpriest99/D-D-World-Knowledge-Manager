import { useEffect, useState } from "react";
import type { Calendar } from "./calendar";
import { useWorldRevision } from "./WorldRevision";
import { DateGroup } from "./InWorldDateSection";
import { emptyDateForm, edgeDateEntries, formFromDate, type DateEntry, type DateForm } from "./inWorldDate";
import { timeStateWarningText, type EdgeDates as EdgeDatesView } from "./edgeDates";

// The since and until fields of an Edge (ADR 0026, ticket 06). Shown only when the World has a calendar, and kept
// apart from the Node's own date. The engine checks the calendar and the order of the two dates; a Time State that
// disagrees with the until shows a gentle warning and changes nothing.
// The Edges list reads the calendar and every Edge's dates in one request each, and passes this row its own dates:
// reading them here would send one request per Edge, and a Node with hundreds of Edges would flood the shell.
// A save moves the World's revision, so the list reads the dates again and this row follows them.
export function EdgeDateFields({
  edgeId,
  calendar,
  dates,
}: {
  edgeId: number;
  calendar: Calendar | null;
  dates: EdgeDatesView | null;
}) {
  const { mutate } = useWorldRevision();
  const [sinceForm, setSinceForm] = useState<DateForm>(emptyDateForm());
  const [untilForm, setUntilForm] = useState<DateForm>(emptyDateForm());
  const [error, setError] = useState("");

  // Editing starts from what is saved each time the stored dates change.
  useEffect(() => {
    setSinceForm(formFromDate(dates?.since?.date ?? null));
    setUntilForm(formFromDate(dates?.until?.date ?? null));
  }, [dates]);

  if (!calendar) return null;

  async function save(since: DateEntry | null, until: DateEntry | null): Promise<boolean> {
    try {
      await mutate<EdgeDatesView>("set_edge_dates", { edgeId, since, until });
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
