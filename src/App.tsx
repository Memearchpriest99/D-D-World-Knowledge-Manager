import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Nodes } from "./Nodes";
import { Search } from "./Search";
import { TierSettings } from "./TierSettings";
import { UndoRedo } from "./UndoRedo";
import { WorldRevisionProvider } from "./WorldRevision";
import { LabelHighlightProvider } from "./LabelHighlight";
import { WorldMenu } from "./WorldMenu";
import type { RestoredWorld } from "./RestoreDialog";
import { reloadKey } from "./reloadKey";
import { restoredNotice } from "./checkpointLabel";
import { CrashPrompt, Diagnostics } from "./DiagnosticsPanel";
import { logUi } from "./diagnostics";
import { AiBanner, AiSettings } from "./AiPanel";
import { LoreSearch } from "./LoreSearch";
import { LoreAssistant } from "./LoreAssistant";
import { Onboarding } from "./OnboardingPanel";
import { OnboardingSummaries } from "./OnboardingSummaries";

interface WorldInfo {
  path: string;
  name: string;
  schema_version: number;
  // What opening this World upgraded (backup copy, demoted loops); empty when nothing changed.
  upgrade_notes: string[];
}

interface RecentWorld {
  path: string;
  name: string;
}

// A path the DM can recognise: the last two folders and the file, not the whole disk path.
export function friendlyPath(path: string): string {
  const sep = path.includes("\\") ? "\\" : "/";
  const parts = path.split(/[\\/]/).filter((p) => p !== "");
  return parts.length <= 3 ? parts.join(sep) : `…${sep}${parts.slice(-2).join(sep)}`;
}

// The only place the UI talks to the World Engine: through named Tauri commands.
export function App() {
  const [world, setWorld] = useState<WorldInfo | null>(null);
  const [recent, setRecent] = useState<RecentWorld[]>([]);
  const [newName, setNewName] = useState("");
  const [error, setError] = useState("");
  // Set by a search jump; Nodes focuses the Node when this changes.
  const [jump, setJump] = useState<{ nodeId: number } | null>(null);
  // Counts restores. The World's whole UI is keyed by it, so a restore remounts everything (no stale state).
  const [restores, setRestores] = useState(0);
  // A short non-blocking status after a restore.
  const [notice, setNotice] = useState("");
  // True from creating a World until onboarding is finished: onboarding is offered only at creation.
  const [onboarding, setOnboarding] = useState(false);
  // Moves when onboarding ends, so the summaries list shows a summary just saved.
  const [onboardingEnded, setOnboardingEnded] = useState(0);

  async function refreshRecent() {
    setRecent(await invoke<RecentWorld[]>("recent_worlds"));
  }

  useEffect(() => {
    refreshRecent().catch((e) => setError(String(e)));
  }, []);

  async function run(action: () => Promise<WorldInfo>): Promise<boolean> {
    try {
      const info = await action();
      setWorld(info);
      setError("");
      setNotice("");
      setOnboarding(false);
      await refreshRecent();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function createWorld() {
    logUi("world.create");
    const created = await run(() => invoke<WorldInfo>("create_world", { name: newName }));
    setNewName("");
    setOnboarding(created);
  }

  async function openPath(path: string) {
    logUi("world.open");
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

  // Closing the World clears its undo history (the rules are session-only), then leaves the World.
  async function closeWorld() {
    logUi("world.close");
    if (world) await invoke("close_world", { worldPath: world.path }).catch(() => undefined);
    setWorld(null);
    setNotice("");
    setOnboarding(false);
  }

  // After a restore the engine has replaced the file: remount the World from its new state.
  function restored(info: RestoredWorld, when: string) {
    setWorld(info);
    setRestores((count) => count + 1);
    setJump(null);
    setError("");
    setOnboarding(false);
    setNotice(restoredNotice(when));
  }

  if (world) {
    // The sidebar head: World title and close, then search. Nodes renders the rest of the panes.
    const head = (
      <>
        <header className="world-head">
          <div>
            <h1>{world.name}</h1>
            <p role="status" title={world.path}>
              {world.name} · {friendlyPath(world.path)}
              {world.upgrade_notes.map((note) => (
                <span key={note} className="upgrade-note">
                  {" "}
                  {note}
                </span>
              ))}
            </p>
          </div>
          <WorldMenu worldPath={world.path} onClose={closeWorld} onRestored={restored} />
        </header>
        <AiBanner />
        {onboarding && (
          <Onboarding
            worldPath={world.path}
            onDone={() => {
              setOnboarding(false);
              setOnboardingEnded((count) => count + 1);
            }}
          />
        )}
        <UndoRedo worldPath={world.path} />
        <Search worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <LoreSearch worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <LoreAssistant worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <OnboardingSummaries worldPath={world.path} refresh={onboardingEnded} />
        <TierSettings worldPath={world.path} />
        <AiSettings />
        <Diagnostics />
        {notice && <p role="status">{notice}</p>}
        {error && <p role="alert">{error}</p>}
      </>
    );
    return (
      <WorldRevisionProvider key={reloadKey(world.path, restores)} worldPath={world.path}>
        <LabelHighlightProvider>
          <main className="world">
            <Nodes worldPath={world.path} jump={jump} head={head} />
          </main>
        </LabelHighlightProvider>
      </WorldRevisionProvider>
    );
  }

  return (
    <main className="start">
      <h1>DM World Knowledge Graph</h1>
      <CrashPrompt />
      <AiBanner />
      <section>
        <h2>New World</h2>
        <input
          aria-label="World name"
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
        {recent.length === 0 && <p className="muted">No recent Worlds yet.</p>}
        <ul className="recent">
          {recent.map((w) => (
            <li key={w.path}>
              <button onClick={() => openPath(w.path)}>{w.name}</button>
              <span className="muted" title={w.path}>
                {friendlyPath(w.path)}
              </span>
            </li>
          ))}
        </ul>
      </section>
      <section>
        <AiSettings />
        <Diagnostics />
      </section>
      {error && <p role="alert">{error}</p>}
    </main>
  );
}
