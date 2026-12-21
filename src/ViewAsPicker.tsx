// The "View as" picker for Graph and Tree mode (ADR 0028, ticket 02): the Audience the canvas is seen through, the
// hide-or-ghost choice (the same app preference as the as-of view), and the "N hidden" chip that returns to everything.
// Every control is a native form control or button, so the keyboard reaches all of them.
import type { AsOfDate, AsOfPreference } from "./asOf";
import { DM_EVERYTHING, hiddenChipLabel, type HiddenInView, type ViewAs } from "./viewAs";

export interface AudienceChoice {
  id: number;
  title: string;
}

export function ViewAsPicker({
  nodes,
  view,
  onView,
  date,
  hidden,
  onReturnToEverything,
  preference,
  onPreference,
}: {
  // Every Node a View as can name, by title.
  nodes: AudienceChoice[];
  view: ViewAs;
  onView: (view: ViewAs) => void;
  // The as-of date (null when off). A view on either filter counts toward the chip.
  date: AsOfDate | null;
  hidden: HiddenInView | null;
  // The chip: clears the Audience and the date in one click.
  onReturnToEverything: () => void;
  preference: AsOfPreference;
  onPreference: (preference: AsOfPreference) => void;
}) {
  const chip = hiddenChipLabel(date, view, hidden);
  return (
    <div role="group" aria-label="View as" className="view-as-picker">
      <label>
        View as
        <select value={view ?? ""} onChange={(ev) => onView(ev.target.value === "" ? DM_EVERYTHING : Number(ev.target.value))}>
          <option value="">DM (everything)</option>
          {nodes.map((n) => (
            <option key={n.id} value={n.id}>
              {n.title}
            </option>
          ))}
        </select>
      </label>
      <fieldset className="view-as-preference">
        <legend>Outside the view</legend>
        <label>
          <input type="radio" name="view-as-preference" checked={preference === "hidden"} onChange={() => onPreference("hidden")} />
          Hidden
        </label>
        <label>
          <input type="radio" name="view-as-preference" checked={preference === "ghosted"} onChange={() => onPreference("ghosted")} />
          Ghosted (dashed and faded)
        </label>
      </fieldset>
      {chip && (
        <button type="button" className="hidden-chip" onClick={onReturnToEverything} title="Show everything">
          {chip}
        </button>
      )}
    </div>
  );
}
