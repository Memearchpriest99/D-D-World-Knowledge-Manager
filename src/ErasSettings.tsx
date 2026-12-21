import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useWorldRevision } from "./WorldRevision";
import { draftsFromEras, draftsToInput, newEraDraft, withoutEra, type Era, type EraDraft } from "./eras";

// The Eras and Epochs part of the Calendar section (ticket 02). The first Era is open at the start; every later Era
// begins on a date, and a boundary can be an Epoch that years count from. Every control is a native form control, so
// the editor works from the keyboard. Deleting a saved Era goes straight to the engine, which hands its span on.
export function ErasSettings({ worldPath }: { worldPath: string }) {
  const { revision, mutate } = useWorldRevision();
  const [drafts, setDrafts] = useState<EraDraft[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    invoke<Era[]>("list_eras", { worldPath })
      .then((eras) => {
        if (current) setDrafts(draftsFromEras(eras));
      })
      .catch((e) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [worldPath, revision]);

  function update(index: number, change: Partial<EraDraft>) {
    setDrafts(drafts.map((draft, i) => (i === index ? { ...draft, ...change } : draft)));
  }

  async function save() {
    setError("");
    try {
      const eras = await mutate<Era[]>("save_eras", { eras: draftsToInput(drafts) });
      setDrafts(draftsFromEras(eras));
    } catch (e) {
      setError(String(e));
    }
  }

  async function remove(index: number) {
    const draft = drafts[index];
    setError("");
    if (draft.position === null) {
      setDrafts(withoutEra(drafts, index));
      return;
    }
    try {
      const eras = await mutate<Era[]>("delete_era", { position: draft.position });
      setDrafts(draftsFromEras(eras));
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <fieldset className="eras-settings">
      <legend>Eras and Epochs</legend>
      <ol className="eras-list">
        {drafts.map((draft, index) => {
          const number = index + 1;
          const first = index === 0;
          return (
            <li key={draft.position ?? `new-${index}`}>
              <fieldset>
                <legend>Era {number}</legend>
                <label>
                  Name of Era {number}
                  <input type="text" value={draft.name} onChange={(e) => update(index, { name: e.target.value })} />
                </label>
                {first ? (
                  <p className="muted">Open at the start. Every date before the next Era falls here.</p>
                ) : (
                  <>
                    <label>
                      Start year of Era {number}
                      <input type="text" inputMode="numeric" value={draft.year} onChange={(e) => update(index, { year: e.target.value })} />
                    </label>
                    <label>
                      Start month of Era {number}
                      <input type="text" inputMode="numeric" value={draft.month} onChange={(e) => update(index, { month: e.target.value })} />
                    </label>
                    <label>
                      Start day of Era {number}
                      <input type="text" inputMode="numeric" value={draft.day} onChange={(e) => update(index, { day: e.target.value })} />
                    </label>
                    <p className="muted">A year alone starts on that year&apos;s first day.</p>
                    <label>
                      <input type="checkbox" checked={draft.epoch} onChange={(e) => update(index, { epoch: e.target.checked })} />
                      Mark the start of Era {number} as an Epoch
                    </label>
                    {draft.epoch && (
                      <>
                        <label>
                          Label before the Epoch, for Era {number - 1}
                          <input
                            type="text"
                            placeholder="BE default"
                            value={draft.beforeLabel}
                            onChange={(e) => update(index, { beforeLabel: e.target.value })}
                          />
                        </label>
                        <label>
                          Label after the Epoch, for Era {number}
                          <input
                            type="text"
                            placeholder="AE default"
                            value={draft.afterLabel}
                            onChange={(e) => update(index, { afterLabel: e.target.value })}
                          />
                        </label>
                        <label>
                          <input type="checkbox" checked={draft.yearZero} onChange={(e) => update(index, { yearZero: e.target.checked })} />
                          Number the Epoch&apos;s own year 0
                        </label>
                      </>
                    )}
                  </>
                )}
                <label>
                  Hook for Era {number}, one line
                  <input type="text" value={draft.hook} onChange={(e) => update(index, { hook: e.target.value })} />
                </label>
                <label>
                  <input type="checkbox" checked={draft.secret} onChange={(e) => update(index, { secret: e.target.checked })} />
                  Secret Era: its name and span stay visible, and it is marked secret
                </label>
                <label>
                  DM Secret for Era {number}
                  <textarea value={draft.dmSecret} onChange={(e) => update(index, { dmSecret: e.target.value })} />
                </label>
                <p className="muted">The DM Secret stays out of search and the assistant unless secrets are included.</p>
                <label>
                  Leading notation for Era {number}
                  <select value={draft.primary} onChange={(e) => update(index, { primary: e.target.value as EraDraft["primary"] })}>
                    <option value="after">Counted after its Epoch</option>
                    <option value="before">Counted back from the next Epoch</option>
                  </select>
                </label>
                <button type="button" onClick={() => remove(index)} disabled={drafts.length === 1}>
                  Delete Era {number}
                </button>
              </fieldset>
            </li>
          );
        })}
      </ol>
      <div className="eras-actions">
        <button type="button" onClick={() => setDrafts([...drafts, newEraDraft(drafts.length + 1)])}>
          Add Era
        </button>
        <button type="button" onClick={save}>
          Save Eras
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
    </fieldset>
  );
}
