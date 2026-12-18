import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  licenceLine,
  missingNoticeText,
  noticeButtonLabel,
  noticeStatusText,
  termsPlaceholder,
  type EndUserTerms,
  type LicenceComponent,
  type LicenceNotice,
  type LicenceScreen,
} from "./licences";

// The Licences section (ticket 32): every component the app ships with its licence names, its source and its notice
// texts. Each text opens read-only, on demand, from a button; a missing text says so. The Terms part shows the DM's file
// when it is present and a plain placeholder when it is not. Mounted only while the Settings dialog is open.
export function LicenceSettings() {
  const [screen, setScreen] = useState<LicenceScreen | null>(null);
  const [terms, setTerms] = useState<EndUserTerms | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<LicenceScreen>("licence_screen")
      .then(setScreen)
      .catch((e) => setError(String(e)));
    invoke<EndUserTerms>("end_user_terms")
      .then(setTerms)
      .catch((e) => setError(String(e)));
  }, []);

  return (
    <>
      {error && <p role="alert">{error}</p>}
      {!screen && !error && <p role="status">Loading the licences…</p>}
      {screen && (
        <>
          <p className="muted">
            Model files go in <code>{screen.modelFolder}</code>. The app's own notices are in <code>{screen.appFolder}</code>.
          </p>
          <ul className="licence-list">
            {screen.components.map((component) => (
              <ComponentRow key={component.name} component={component} />
            ))}
          </ul>
        </>
      )}
      <section aria-labelledby="settings-terms-heading" className="licence-terms">
        <h4 id="settings-terms-heading">Terms</h4>
        {terms?.text ? (
          <>
            <p>
              The DM's end-user terms, from <code>{terms.path}</code>:
            </p>
            <textarea readOnly aria-label="End-user terms" value={terms.text} rows={10} className="licence-text" />
          </>
        ) : (
          <p>{termsPlaceholder()}</p>
        )}
        {terms && <p className="muted">The file is <code>{terms.path}</code>.</p>}
      </section>
    </>
  );
}

function ComponentRow({ component }: { component: LicenceComponent }) {
  return (
    <li className="licence-component">
      <h4>{component.name}</h4>
      <p className="muted">{licenceLine(component)}</p>
      {component.source && <p className="muted">Source: {component.source}</p>}
      {component.notices.length === 0 ? (
        <p className="muted">No licence text is listed for this component.</p>
      ) : (
        <ul aria-label={`Licence texts for ${component.name}`} className="licence-notices">
          {component.notices.map((notice) => (
            <NoticeRow key={`${notice.origin}:${notice.path}`} notice={notice} />
          ))}
        </ul>
      )}
    </li>
  );
}

// One notice: its name, licence and state, and a toggle that shows its text read-only. The text loads on the first open.
function NoticeRow({ notice }: { notice: LicenceNotice }) {
  const [shown, setShown] = useState(false);
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState("");
  const panel = `licence-text-${notice.origin}-${notice.path.replace(/[^a-zA-Z0-9]+/g, "-")}`;

  async function toggle() {
    const next = !shown;
    setShown(next);
    if (next && notice.status === "present" && text === null) {
      try {
        setText(await invoke<string>("licence_text", { source: notice.origin, path: notice.path }));
      } catch (e) {
        setError(String(e));
      }
    }
  }

  return (
    <li className="licence-notice">
      <span>{notice.name}</span> <span className="muted">{notice.licence}</span>{" "}
      <span className="muted">{noticeStatusText(notice)}</span>
      {notice.source && <span className="muted"> Source: {notice.source}</span>}
      {notice.provenance && <p className="muted">{notice.provenance}</p>}
      <button type="button" aria-expanded={shown} aria-controls={panel} onClick={() => void toggle()}>
        {noticeButtonLabel(notice.name, shown)}
      </button>
      {shown && (
        <div id={panel}>
          {notice.status === "missing" && <p role="status">{missingNoticeText(notice)}</p>}
          {notice.status === "damaged" && (
            <p role="status">
              The licence text {notice.name} does not match the copy the release pins, so it is not shown.
            </p>
          )}
          {notice.status === "present" && error && <p role="alert">{error}</p>}
          {notice.status === "present" && !error && text === null && <p role="status">Loading the licence text…</p>}
          {notice.status === "present" && text !== null && (
            <textarea
              readOnly
              aria-label={`Licence text: ${notice.name}`}
              value={text}
              rows={12}
              className="licence-text"
            />
          )}
        </div>
      )}
    </li>
  );
}
