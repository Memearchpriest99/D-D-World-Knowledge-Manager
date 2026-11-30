import { useState } from "react";
import { useWorldRevision } from "./WorldRevision";
import { useFlushRegistry } from "./FlushContext";
import { flushThen } from "./flush";
import type { EdgeStateFields } from "./edgeState";

// Two labelled selects for one Edge's Time State and Certainty. Native selects are keyboard operable.
// Each change is a write through mutate, so every view refreshes.
export function EdgeStateControls({ edge }: { edge: EdgeStateFields & { id: number } }) {
  const { mutate } = useWorldRevision();
  // Pending card typing is saved before the write, so the flip never runs ahead of unsaved text (ticket 30).
  const flushes = useFlushRegistry();
  const [error, setError] = useState("");

  async function change(command: string, state: string) {
    try {
      await flushThen(flushes, () => mutate(command, { id: edge.id, state }));
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <span className="edge-state-controls">
      <label>
        Time State{" "}
        <select
          aria-label={`Time State for edge ${edge.id}`}
          value={edge.time_state}
          onChange={(ev) => void change("set_edge_time_state", ev.target.value)}
        >
          <option value="current">Current</option>
          <option value="past">Past</option>
        </select>
      </label>{" "}
      <label>
        Certainty{" "}
        <select
          aria-label={`Certainty for edge ${edge.id}`}
          value={edge.certainty}
          onChange={(ev) => void change("set_edge_certainty", ev.target.value)}
        >
          <option value="canon">Canon</option>
          <option value="rumor">Rumor</option>
        </select>
      </label>
      {error && <span role="alert">{error}</span>}
    </span>
  );
}
