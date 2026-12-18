import { useEffect, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  LICENCE_TEXT_NOTE,
  licenceLines,
  needsDownload,
  offerText,
  progressText,
  type AiStatus,
  type DownloadOffer,
  type DownloadProgress,
} from "./ai";
import { logUi } from "./diagnostics";

// Offers the chosen tier's download when AI is off for want of a model (ADR 0011), with a progress bar and
// Cancel. A stopped download continues where it stopped the next time.
export function ModelDownload({ status, onStatus }: { status: AiStatus | null; onStatus: (s: AiStatus) => void }) {
  const [offer, setOffer] = useState<DownloadOffer | null>(null);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const wanted = status !== null && needsDownload(status);

  useEffect(() => {
    if (!wanted) {
      setOffer(null);
      return;
    }
    let live = true;
    invoke<DownloadOffer | null>("model_download_plan")
      .then((o) => {
        if (live) setOffer(o);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [wanted, status]);

  async function start() {
    const onProgress = new Channel<DownloadProgress>();
    onProgress.onmessage = setProgress;
    setRunning(true);
    setError("");
    logUi("ai.download-start");
    try {
      onStatus(await invoke<AiStatus>("download_models", { onProgress }));
      setProgress(null);
    } catch (e) {
      setError(String(e));
      logUi("ai.download-stopped");
    } finally {
      setRunning(false);
    }
  }

  if (!offer && !running) return error ? <p role="alert">{error}</p> : null;
  return (
    <section className="ai-download" aria-label="Model download">
      {offer && <p>{offerText(offer)}</p>}
      {offer && (
        <div className="ai-licences">
          <p className="muted">Licences:</p>
          <ul aria-label="Licences">
            {licenceLines(offer).map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          <p className="muted">{LICENCE_TEXT_NOTE}</p>
        </div>
      )}
      {offer?.configured && !running && (
        <button type="button" onClick={() => void start()}>
          {progress ? "Continue download" : "Download"}
        </button>
      )}
      {running && (
        <button type="button" onClick={() => void invoke("cancel_model_download")}>
          Cancel download
        </button>
      )}
      {progress && (
        <>
          <progress aria-label="Download progress" max={progress.totalBytes} value={progress.doneBytes} />
          <p className="muted" aria-live="polite">
            {progressText(progress)}
          </p>
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
