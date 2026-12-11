import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  bundleNotice,
  crashPrompt,
  logUi,
  VERBOSE_AI_WARNING,
  type DiagnosticSettings,
  type PreviousExit,
} from "./diagnostics";

async function exportBundle(): Promise<string> {
  const path = await invoke<string>("export_diagnostic_bundle");
  logUi("diagnostics.export");
  return bundleNotice(path);
}

// Log switches and the diagnostic bundle (ADR 0021). The bundle holds logs, system info and settings,
// never a World file, and is only saved on disk: nothing is uploaded.
export function Diagnostics() {
  const [settings, setSettings] = useState<DiagnosticSettings | null>(null);
  const [status, setStatus] = useState("");
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    invoke<DiagnosticSettings>("diagnostic_settings")
      .then(setSettings)
      .catch(() => undefined);
  }, []);

  async function change(next: DiagnosticSettings) {
    try {
      setSettings(await invoke<DiagnosticSettings>("set_diagnostic_settings", { settings: next }));
    } catch (e) {
      setStatus(String(e));
      setFailed(true);
    }
  }

  async function exportNow() {
    try {
      setStatus(await exportBundle());
      setFailed(false);
    } catch (e) {
      setStatus(String(e));
      setFailed(true);
    }
  }

  return (
    <details className="diagnostics">
      <summary>Diagnostics</summary>
      {settings && (
        <>
          <label>
            <input
              type="checkbox"
              checked={settings.debug_logging}
              onChange={(e) => void change({ ...settings, debug_logging: e.target.checked })}
            />{" "}
            Detailed (debug) logging
          </label>
          <label>
            <input
              type="checkbox"
              checked={settings.verbose_ai_logging}
              onChange={(e) => void change({ ...settings, verbose_ai_logging: e.target.checked })}
            />{" "}
            Verbose AI logging
          </label>
          {settings.verbose_ai_logging && (
            <p role="alert" className="diagnostics-warning">
              {VERBOSE_AI_WARNING}
            </p>
          )}
        </>
      )}
      <p className="muted">
        The log keeps ids, lengths and timings, not your lore. A bundle holds the recent logs and system
        information, never a World file.
      </p>
      <button type="button" onClick={() => void exportNow()}>
        Export diagnostic bundle
      </button>
      {status && <p role={failed ? "alert" : "status"}>{status}</p>}
    </details>
  );
}

// Offered once at launch when the last run did not end cleanly.
export function CrashPrompt() {
  const [message, setMessage] = useState<string | null>(null);
  const [status, setStatus] = useState("");
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    invoke<PreviousExit>("previous_exit")
      .then((previous) => setMessage(crashPrompt(previous)))
      .catch(() => undefined);
  }, []);

  if (!message || dismissed) return null;
  return (
    <aside className="crash-prompt" role="alert" aria-label="Diagnostic bundle offer">
      <p>{message} You can save a diagnostic bundle to send to the person who makes the app.</p>
      <button
        type="button"
        onClick={() =>
          void exportBundle().then(setStatus, (e) => setStatus(String(e)))
        }
      >
        Save diagnostic bundle
      </button>
      <button type="button" onClick={() => setDismissed(true)}>
        Not now
      </button>
      {status && <p role="status">{status}</p>}
    </aside>
  );
}
