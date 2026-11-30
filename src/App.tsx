import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface WorldInfo {
  schema_version: number;
}

// The only place the UI talks to the World Engine: through named Tauri commands.
export function App() {
  const [path, setPath] = useState("");
  const [result, setResult] = useState<string>("");

  async function initWorld() {
    try {
      const info = await invoke<WorldInfo>("init_world", { path });
      setResult(`World ready at schema version ${info.schema_version}`);
    } catch (e) {
      setResult(String(e));
    }
  }

  return (
    <main>
      <input
        value={path}
        placeholder="Path to a .world file"
        onChange={(e) => setPath(e.target.value)}
      />
      <button onClick={initWorld} disabled={path.trim() === ""}>
        Initialise world
      </button>
      {result && <p role="status">{result}</p>}
    </main>
  );
}
