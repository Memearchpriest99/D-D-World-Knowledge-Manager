import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  backendRows,
  bannerText,
  benchmarkRows,
  deviceLabel,
  deviceNotes,
  needsDownload,
  noticeText,
  statusLine,
  type AiStatus,
  type PickerDevice,
} from "./ai";
import { logUi } from "./diagnostics";
import { ModelDownload } from "./ModelDownload";

interface AiContextValue {
  status: AiStatus | null;
  setStatus: (status: AiStatus) => void;
  pickerOpen: boolean;
  setPickerOpen: (open: boolean) => void;
}

const AiContext = createContext<AiContextValue | null>(null);

export function useAi(): AiContextValue {
  const value = useContext(AiContext);
  if (!value) throw new Error("AiProvider is missing");
  return value;
}

// The AI supervisor's state for the whole app: read once, then kept current by the shell's "ai-status"
// event (the start-up load finishes in the background) and by the commands below.
export function AiProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);

  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | null = null;
    // Listen first, then read: a status that changed in between arrives as an event.
    listen<AiStatus>("ai-status", (e) => setStatus(e.payload))
      .then((stop) => {
        if (!live) return stop();
        unlisten = stop;
        return invoke<AiStatus>("ai_status").then((s) => {
          if (live) setStatus((current) => current ?? s);
        });
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, []);

  return <AiContext.Provider value={{ status, setStatus, pickerOpen, setPickerOpen }}>{children}</AiContext.Provider>;
}

/** The AI supervisor's state now (null until first read), for features that depend on it. */
export function useAiStatus(): AiStatus | null {
  return useAi().status;
}

// The AI state for features that offer more when AI is on (ticket 09); null until it is first read.
export function useAiState(): AiStatus["state"] | null {
  return useContext(AiContext)?.status?.state ?? null;
}

// Shown whenever AI is unavailable, on every screen, until it is fixed. It links to the GPU picker.
export function AiBanner() {
  const { status, setPickerOpen } = useAi();
  const text = status ? bannerText(status) : null;
  if (!text) return null;
  return (
    <aside className="ai-banner" role="alert" aria-label="AI unavailable">
      <p>{text}</p>
      {status && needsDownload(status) && (
        <button
          type="button"
          onClick={() => {
            logUi("ai.banner-open-download");
            setPickerOpen(true);
            document.getElementById("ai-settings")?.scrollIntoView({ block: "nearest" });
          }}
        >
          Download model
        </button>
      )}
      <button
        type="button"
        onClick={() => {
          logUi("ai.banner-open-picker");
          setPickerOpen(true);
          document.getElementById("ai-settings")?.scrollIntoView({ block: "nearest" });
        }}
      >
        Choose GPU
      </button>
    </aside>
  );
}

let nextRequest = 1;

// Sends one prompt and streams the reply, with Cancel. A quick way to see the model work.
function TryModel({ ready }: { ready: boolean }) {
  const [prompt, setPrompt] = useState("");
  const [reply, setReply] = useState("");
  const [running, setRunning] = useState<number | null>(null);
  const [note, setNote] = useState("");

  async function send() {
    const id = nextRequest++;
    const onToken = new Channel<string>();
    onToken.onmessage = (piece) => setReply((text) => text + piece);
    setReply("");
    setNote("");
    setRunning(id);
    logUi("ai.try-model", { request: id });
    try {
      const done = await invoke<{ cancelled: boolean; tokens: number }>("ai_generate", {
        requestId: id,
        prompt,
        onToken,
      });
      setNote(done.cancelled ? "Cancelled." : "");
    } catch (e) {
      setNote(String(e));
    } finally {
      setRunning(null);
    }
  }

  return (
    <div className="ai-try">
      <label>
        Try the model
        <textarea aria-label="Prompt" value={prompt} onChange={(e) => setPrompt(e.target.value)} rows={2} />
      </label>
      <button type="button" disabled={!ready || running !== null || prompt.trim() === ""} onClick={() => void send()}>
        Send
      </button>
      {running !== null && (
        <button type="button" onClick={() => void invoke("ai_cancel", { requestId: running })}>
          Cancel
        </button>
      )}
      {(reply || running !== null) && (
        <p className="ai-reply" aria-label="Model reply" aria-live="polite">
          {reply}
        </p>
      )}
      {note && <p role="status">{note}</p>}
    </div>
  );
}

// The AI section: what runs where, notices, the GPU picker (with Retry for a failed GPU) and Check Again.
export function AiSettings() {
  const { status, setStatus, pickerOpen, setPickerOpen } = useAi();
  const [devices, setDevices] = useState<PickerDevice[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const details = useRef<HTMLDetailsElement>(null);

  const refreshDevices = useCallback(async () => {
    try {
      setDevices(await invoke<PickerDevice[]>("gpu_picker"));
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    if (pickerOpen) void refreshDevices();
  }, [pickerOpen, refreshDevices, status]);

  async function act(event: string, run: () => Promise<AiStatus>) {
    setBusy(true);
    setError("");
    logUi(event);
    try {
      setStatus(await run());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
    await refreshDevices();
  }

  return (
    <details
      id="ai-settings"
      ref={details}
      className="ai-settings"
      open={pickerOpen}
      onToggle={() => setPickerOpen(details.current?.open ?? false)}
    >
      <summary>AI and GPU</summary>
      <p role="status">{status ? statusLine(status) : "AI is starting…"}</p>
      {status && backendRows(status).length > 0 && (
        <ul className="ai-backends">
          {[...backendRows(status), ...benchmarkRows(status)].map((row) => (
            <li key={row} className="muted">
              {row}
            </li>
          ))}
        </ul>
      )}
      {status?.notices.map((notice) => (
        <p key={noticeText(notice)} role="status" className="ai-notice">
          {noticeText(notice)}
        </p>
      ))}
      <ModelDownload status={status} onStatus={setStatus} />
      <fieldset className="ai-picker" disabled={busy}>
        <legend>GPU for AI</legend>
        {devices.length === 0 && <p className="muted">No GPUs found.</p>}
        {devices.map((d) => (
          <div key={d.key} className="ai-device">
            <label>
              <input
                type="radio"
                name="ai-gpu"
                checked={d.selected}
                onChange={() => void act("ai.choose-gpu", () => invoke<AiStatus>("choose_gpu", { key: d.key }))}
              />{" "}
              {deviceLabel(d)}
            </label>
            <span className="muted">{deviceNotes(d).join(" · ")}</span>
            {d.failed && (
              <button
                type="button"
                onClick={() => void act("ai.retry-gpu", () => invoke<AiStatus>("choose_gpu", { key: d.key }))}
              >
                Retry
              </button>
            )}
          </div>
        ))}
      </fieldset>
      <button type="button" disabled={busy} onClick={() => void act("ai.recheck", () => invoke<AiStatus>("recheck_ai"))}>
        Check Again
      </button>
      {error && <p role="alert">{error}</p>}
      <button
        type="button"
        onClick={() => document.getElementById("settings-licences")?.scrollIntoView({ block: "nearest" })}
      >
        Licences
      </button>
      <TryModel ready={status?.state === "ready"} />
    </details>
  );
}
