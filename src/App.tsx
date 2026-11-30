import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Nodes } from "./Nodes";
import { Search } from "./Search";

interface WorldInfo {
  path: string;
  name: string;
  schema_version: number;
}

interface RecentWorld {
  path: string;
  name: string;
}

// The only place the UI talks to the World Engine: through named Tauri commands.
export function App() {
  const [world, setWorld] = useState<WorldInfo | null>(null);
  const [recent, setRecent] = useState<RecentWorld[]>([]);
  const [newName, setNewName] = useState("");
  const [error, setError] = useState("");
  // Set by a search jump; Nodes focuses the Node when this changes.
  const [jump, setJump] = useState<{ nodeId: number } | null>(null);

  async function refreshRecent() {
    setRecent(await invoke<RecentWorld[]>("recent_worlds"));
  }

  useEffect(() => {
    refreshRecent().catch((e) => setError(String(e)));
  }, []);

  async function run(action: () => Promise<WorldInfo>) {
    try {
      const info = await action();
      setWorld(info);
      setError("");
      await refreshRecent();
    } catch (e) {
      setError(String(e));
    }
  }

  async function createWorld() {
    await run(() => invoke<WorldInfo>("create_world", { name: newName }));
    setNewName("");
  }

  async function openPath(path: string) {
    await run(() => invoke<WorldInfo>("open_world", { path }));
  }

  async function openFromDisk() {
    const picked = await open({
      multiple: false,
      filters: [{ name: "DM World", extensions: ["world"] }],
    });
    if (typeof picked === "string") {
      await openPath(picked);
    }
  }

  if (world) {
    return (
      <main>
        <h1>{world.name}</h1>
        <p role="status">
          Open at schema version {world.schema_version}: {world.path}
        </p>
        <button onClick={() => setWorld(null)}>Close World</button>
        <Search worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <Nodes worldPath={world.path} jump={jump} />
        {error && <p role="alert">{error}</p>}
      </main>
    );
  }

  return (
    <main>
      <section>
        <h2>New World</h2>
        <input
          value={newName}
          placeholder="World name"
          onChange={(e) => setNewName(e.target.value)}
        />
        <button onClick={createWorld} disabled={newName.trim() === ""}>
          Create World
        </button>
      </section>
      <section>
        <button onClick={openFromDisk}>Open World…</button>
      </section>
      <section>
        <h2>Recent Worlds</h2>
        {recent.length === 0 && <p>No recent Worlds yet.</p>}
        <ul>
          {recent.map((w) => (
            <li key={w.path}>
              <button onClick={() => openPath(w.path)}>{w.name}</button>
            </li>
          ))}
        </ul>
      </section>
      {error && <p role="alert">{error}</p>}
    </main>
  );
}
