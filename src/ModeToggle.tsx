import { useRef, type KeyboardEvent } from "react";
import { moveRadioIndex } from "./hopRange";
import { modeLabel, type ViewMode } from "./viewMode";

// Graph / Tree (/ Timeline when there is a calendar): a labelled segmented control with radio semantics. Arrow keys move between
// the options and select them, as the hop switcher does.
export function ModeToggle({
  mode,
  modes,
  onModeChange,
}: {
  mode: ViewMode;
  modes: readonly ViewMode[];
  onModeChange: (mode: ViewMode) => void;
}) {
  const radios = useRef<(HTMLButtonElement | null)[]>([]);

  function onKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const next = moveRadioIndex(index, modes.length, event.key);
    if (next === null) return;
    event.preventDefault();
    onModeChange(modes[next]);
    radios.current[next]?.focus();
  }

  return (
    <div role="radiogroup" aria-label="View mode" className="hop-segments mode-toggle">
      {modes.map((option, index) => {
        const checked = option === mode;
        return (
          <button
            key={option}
            ref={(el) => {
              radios.current[index] = el;
            }}
            type="button"
            role="radio"
            aria-checked={checked}
            tabIndex={checked ? 0 : -1}
            onClick={() => onModeChange(option)}
            onKeyDown={(event) => onKey(event, index)}
          >
            {modeLabel(option)}
          </button>
        );
      })}
    </div>
  );
}
