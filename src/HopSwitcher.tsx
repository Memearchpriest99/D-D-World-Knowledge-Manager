import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { BUILT_IN_HOPS, checkCustomHop, hopLabel, moveRadioIndex, rangeOptions, type HopRange } from "./hopRange";

// The hop range switcher, shared by graph mode and (later) tree mode: a radio group 1 · 2 · 3 · All,
// then the DM's saved custom hop buttons, then More depths, which opens a small form for a new one.
// Custom buttons are stored in the World file; saving or removing one does not bump the revision,
// so the list is reloaded here after each change.
export function HopSwitcher({
  worldPath,
  range,
  onRangeChange,
}: {
  worldPath: string;
  range: HopRange;
  onRangeChange: (range: HopRange) => void;
}) {
  const { revision } = useWorldRevision();
  const [saved, setSaved] = useState<number[]>([]);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const [message, setMessage] = useState("");
  const radios = useRef<(HTMLButtonElement | null)[]>([]);
  const messageId = useId();
  const options = rangeOptions(saved);
  const customHops = saved.filter((n) => !BUILT_IN_HOPS.includes(n));

  useEffect(() => {
    let current = true;
    invoke<number[]>("list_hop_buttons", { worldPath })
      .then((list) => {
        if (current) setSaved(list);
      })
      .catch((e) => {
        if (current) setMessage(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

  function onRadioKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const next = moveRadioIndex(index, options.length, event.key);
    if (next === null) return;
    event.preventDefault();
    onRangeChange(options[next]);
    radios.current[next]?.focus();
  }

  function cancelAdd() {
    setAdding(false);
    setDraft("");
    setMessage("");
  }

  async function addCustom() {
    const check = checkCustomHop(draft, saved);
    if (!check.ok) {
      setMessage(check.message);
      return;
    }
    try {
      const list = await invoke<number[]>("add_hop_button", { worldPath, number: check.value });
      setSaved(list);
      cancelAdd();
      onRangeChange(check.value);
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function removeCustom(number: number) {
    try {
      const list = await invoke<number[]>("remove_hop_button", { worldPath, number });
      setSaved(list);
      setMessage("");
      if (range === number) onRangeChange(1);
    } catch (e) {
      setMessage(String(e));
    }
  }

  return (
    <div className="hop-switcher">
      <div className="hop-segments">
        <div role="radiogroup" aria-label="Hop range" className="hop-radios">
          {options.map((option, index) => {
            const checked = option === range;
            return (
              <button
                key={String(option)}
                ref={(el) => {
                  radios.current[index] = el;
                }}
                type="button"
                role="radio"
                aria-checked={checked}
                tabIndex={checked ? 0 : -1}
                onClick={() => onRangeChange(option)}
                onKeyDown={(event) => onRadioKey(event, index)}
              >
                {hopLabel(option)}
              </button>
            );
          })}
        </div>
        {customHops.length > 0 && (
          // The remove buttons sit outside the radiogroup: a radiogroup may only own radio buttons.
          <div role="group" aria-label="Custom hop buttons" className="hop-removes">
            {customHops.map((number) => (
              <button
                key={number}
                type="button"
                className="hop-chip-remove"
                aria-label={`Remove the ${number}-hop button`}
                onClick={() => void removeCustom(number)}
              >
                ×
              </button>
            ))}
          </div>
        )}
      </div>
      {adding ? (
        <form
          className="hop-add"
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            void addCustom();
          }}
        >
          <label className="hop-add-label">
            Hops (1 to 20)
            <input
              className="hop-add-input"
              inputMode="numeric"
              autoFocus
              value={draft}
              aria-invalid={message !== ""}
              aria-describedby={message !== "" ? messageId : undefined}
              onChange={(event) => setDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Escape") cancelAdd();
              }}
            />
          </label>
          <button type="submit">Add</button>
          <button type="button" onClick={cancelAdd}>
            Cancel
          </button>
        </form>
      ) : (
        <button type="button" title="Add a button for another number of hops" onClick={() => setAdding(true)}>
          More depths
        </button>
      )}
      {message !== "" && (
        <p id={messageId} role="alert" className="hop-message">
          {message}
        </p>
      )}
    </div>
  );
}
