import { useEffect, useRef, useState, type ReactNode } from "react";
import { AiSettings, useAi } from "./AiPanel";
import { Diagnostics } from "./DiagnosticsPanel";
import { CalendarSettings } from "./CalendarSettings";
import { LabelCatalogue } from "./LabelCatalogue";
import { LicenceSettings } from "./LicenceSettings";
import { OnboardingSummaries } from "./OnboardingSummaries";
import { ShortcutList } from "./ShortcutList";
import { TierSettings } from "./TierSettings";
import { settingsSections, type LabelFilterRequest, type SettingsSection } from "./settingsSections";

// One request per Settings or Shortcuts press (or Ctrl+/). The dialog opens on each new request; a section, when given,
// is scrolled into view.
export interface SettingsRequest {
  section: SettingsSection | null;
  seq: number;
}

// The settings dialog (ticket 02): one modal behind the gear, with a labelled section for each setting. With no World open
// (worldPath undefined) it offers AI and GPU and Diagnostics only. Escape closes it, Tab stays inside, and focus goes back to
// the control that opened it. Each section mounts only while the dialog is open, so it reads its data then. Changes apply
// at once: they go through the World's shared write path, so the canvas behind refreshes by revision.
export function SettingsDialog({
  worldPath,
  request,
  onFilterLabel,
}: {
  worldPath?: string;
  request: SettingsRequest | null;
  onFilterLabel?: (request: LabelFilterRequest) => void;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  // The last request shown. A dialog that mounts with an old request (after a World opens or closes) does not reopen.
  const shownSeq = useRef(request?.seq ?? null);
  const [open, setOpen] = useState(false);
  const { pickerOpen, setPickerOpen } = useAi();
  const sections = settingsSections(worldPath !== undefined);
  const has = (section: SettingsSection) => sections.includes(section);

  function show() {
    const dialog = dialogRef.current;
    if (!dialog || dialog.open) return;
    openerRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.showModal();
    // Focus starts on Close. Without this, showModal focuses the first control in the dialog, which is a section's VocabHint
    // when sections are still mounted (a reopen before the earlier close was handled). A hint takes Escape while it is open.
    closeRef.current?.focus();
    setOpen(true);
  }

  useEffect(() => {
    if (request && request.seq !== shownSeq.current) {
      shownSeq.current = request.seq;
      show();
    }
  }, [request]);

  // The AI banner's Download and Choose GPU actions set the AI picker open; the AI section lives here, so they open the dialog.
  useEffect(() => {
    if (pickerOpen) show();
  }, [pickerOpen]);

  // Tab stays inside the open dialog, wrapping at either end. Checked on the document, so it also holds when focus is on the page.
  useEffect(() => {
    if (!open) return;
    function trapTab(ev: KeyboardEvent) {
      const dialog = dialogRef.current;
      if (ev.key !== "Tab" || !dialog) return;
      const items = Array.from(dialog.querySelectorAll<HTMLElement>("button, input, select, textarea, summary, [tabindex]")).filter(
        (el) => !(el as HTMLButtonElement).disabled && el.tabIndex >= 0,
      );
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      const inside = active !== null && dialog.contains(active);
      if (ev.shiftKey && (!inside || active === first)) {
        ev.preventDefault();
        last.focus();
      } else if (!ev.shiftKey && (!inside || active === last)) {
        ev.preventDefault();
        first.focus();
      }
    }
    document.addEventListener("keydown", trapTab, true);
    return () => document.removeEventListener("keydown", trapTab, true);
  }, [open]);

  // The Shortcuts entry opens the dialog on its list: scroll that section into view once it is mounted.
  useEffect(() => {
    if (!open || !request?.section) return;
    document.getElementById(`settings-${request.section}`)?.scrollIntoView({ block: "start" });
  }, [open, request]);

  function closed() {
    // The close event runs in a later task than the close. If the dialog was reopened in between (Escape, then Ctrl+/ before
    // the event ran), this event is stale: the dialog is open again and keeps its sections.
    if (dialogRef.current?.open) return;
    setOpen(false);
    // The AI section's open state follows the dialog, so the banner can open it again.
    if (pickerOpen) setPickerOpen(false);
    const opener = openerRef.current;
    openerRef.current = null;
    // Focus goes back to the control that opened the dialog. A keyboard open from the page (Ctrl+/) has no control, so it goes to the gear.
    if (opener && opener.isConnected && opener !== document.body) opener.focus();
    else document.getElementById("settings-gear")?.focus();
  }

  return (
    <dialog ref={dialogRef} className="settings-dialog" aria-labelledby="settings-title" onClose={closed}>
      <h2 id="settings-title">Settings</h2>
      {open && (
        <>
          {has("tiers") && worldPath !== undefined && (
            <Titled id="tiers" title="Tiers">
              <TierSettings worldPath={worldPath} />
            </Titled>
          )}
          {has("ai") && (
            <section id="settings-ai" aria-label="AI and GPU" className="scroll-frame scroll-frame--wide">
              <AiSettings />
            </section>
          )}
          {has("diagnostics") && (
            <section id="settings-diagnostics" aria-label="Diagnostics" className="scroll-frame scroll-frame--wide">
              <Diagnostics />
            </section>
          )}
          {has("licences") && (
            <Titled id="licences" title="Licences">
              <LicenceSettings />
            </Titled>
          )}
          {has("labels") && worldPath !== undefined && (
            <Titled id="labels" title="Labels">
              <LabelCatalogue worldPath={worldPath} onFilterTo={(filter) => onFilterLabel?.(filter)} />
            </Titled>
          )}
          {has("calendar") && worldPath !== undefined && (
            <Titled id="calendar" title="Calendar">
              <CalendarSettings worldPath={worldPath} />
            </Titled>
          )}
          {has("summaries") && worldPath !== undefined && (
            <Titled id="summaries" title="Onboarding summaries">
              <OnboardingSummaries worldPath={worldPath} />
            </Titled>
          )}
          {has("shortcuts") && worldPath !== undefined && (
            <Titled id="shortcuts" title="Keyboard shortcuts">
              <ShortcutList />
            </Titled>
          )}
        </>
      )}
      <button ref={closeRef} type="button" onClick={() => dialogRef.current?.close()}>
        Close
      </button>
    </dialog>
  );
}

// A settings section with its heading. The heading names the region.
function Titled({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section aria-labelledby={`settings-${id}`} className="scroll-frame scroll-frame--wide">
      <h3 id={`settings-${id}`}>{title}</h3>
      {children}
    </section>
  );
}
