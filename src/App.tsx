import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Nodes } from "./Nodes";
import { Search } from "./Search";
import { SettingsDialog, type SettingsRequest } from "./SettingsDialog";
import type { LabelFilterRequest, SettingsSection } from "./settingsSections";
import { UndoRedo } from "./UndoRedo";
import { WorldRevisionProvider } from "./WorldRevision";
import { LabelHighlightProvider } from "./LabelHighlight";
import { WorldMenu } from "./WorldMenu";
import type { RestoredWorld } from "./RestoreDialog";
import { reloadKey } from "./reloadKey";
import { restoredNotice } from "./checkpointLabel";
import { CrashPrompt } from "./DiagnosticsPanel";
import { logUi } from "./diagnostics";
import { AiBanner } from "./AiPanel";
import { LoreSearch } from "./LoreSearch";
import { LoreAssistant } from "./LoreAssistant";
import { Onboarding } from "./OnboardingPanel";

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
  // The settings dialog opens on each new request (the gear, the Shortcuts entry or Ctrl+/).
  const [settings, setSettings] = useState<SettingsRequest | null>(null);
  // A request that moves the Node list's Label filter (a refused or deleted Label in settings).
  const [labelFilter, setLabelFilter] = useState<LabelFilterRequest | null>(null);

  function openSettings(section: SettingsSection | null = null) {
    setSettings((previous) => ({ section, seq: (previous?.seq ?? 0) + 1 }));
  }

  // Ctrl+/ opens the keyboard list from anywhere in a World.
  useEffect(() => {
    if (!world) return;
    function onKey(ev: KeyboardEvent) {
      if ((ev.ctrlKey || ev.metaKey) && ev.key === "/") {
        ev.preventDefault();
        openSettings("shortcuts");
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [world]);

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
          <div className="world-head-actions">
            <button type="button" onClick={() => openSettings("shortcuts")}>
              Shortcuts
            </button>
            <button id="settings-gear" type="button" aria-label="Settings" title="Settings" onClick={() => openSettings()}>
              ⚙
            </button>
            <WorldMenu worldPath={world.path} onClose={closeWorld} onRestored={restored} />
          </div>
        </header>
        <AiBanner />
        {onboarding && (
          <Onboarding
            worldPath={world.path}
            onDone={() => setOnboarding(false)}
          />
        )}
        <UndoRedo worldPath={world.path} />
        <Search worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <LoreSearch worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <LoreAssistant worldPath={world.path} onJump={(nodeId) => setJump({ nodeId })} />
        <SettingsDialog worldPath={world.path} request={settings} onFilterLabel={setLabelFilter} />
        {notice && <p role="status">{notice}</p>}
        {error && <p role="alert">{error}</p>}
      </>
    );
    return (
      <WorldRevisionProvider key={reloadKey(world.path, restores)} worldPath={world.path}>
        <LabelHighlightProvider>
          <main className="world">
            <Nodes worldPath={world.path} jump={jump} head={head} labelFilter={labelFilter} />
          </main>
        </LabelHighlightProvider>
      </WorldRevisionProvider>
    );
  }

  return (
    <main className="start">
      <div className="start-head">
        <h1>DM World Knowledge Graph</h1>
        <button id="settings-gear" type="button" aria-label="Settings" title="Settings" onClick={() => openSettings()}>
          ⚙
        </button>
      </div>
      <SettingsDialog request={settings} />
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
      {error && <p role="alert">{error}</p>}
    </main>
  );
}
