// The licence screen's data and wording (ticket 32, ADR 0013 condition 4). The shapes mirror src-tauri/src/licences.rs and
// crates/model-delivery/src/licences.rs. Pure logic, so node --test can pin it; the component is LicenceSettings.tsx.

export type NoticeStatus = "present" | "missing" | "damaged";

export interface LicenceNotice {
  /** "app": the installer's own notice. "folder": a notice beside the installed model files. */
  origin: "app" | "folder";
  /** The key the text is read by: an installer key, or a path in the model folder. */
  path: string;
  name: string;
  licence: string;
  source: string | null;
  provenance: string | null;
  status: NoticeStatus;
}

export interface LicenceComponent {
  name: string;
  licences: string[];
  source: string | null;
  notices: LicenceNotice[];
}

export interface LicenceScreen {
  modelFolder: string;
  appFolder: string;
  components: LicenceComponent[];
}

export interface EndUserTerms {
  path: string;
  text: string | null;
}

/** The file the DM writes the end-user terms into, in the app data folder. Must match TERMS_FILE in licences.rs. */
export const TERMS_FILE_NAME = "end-user-terms.txt";

/** "Licence: MIT, Apache-2.0", or a plain statement when the manifest records none. */
export function licenceLine(component: LicenceComponent): string {
  return component.licences.length > 0 ? `Licence: ${component.licences.join(", ")}` : "Licence: not recorded";
}

/** The word for a notice's state. Damage is named as damage, not as missing. */
export function noticeStatusText(notice: LicenceNotice): string {
  if (notice.status === "present") return "Present";
  if (notice.status === "missing") return "Missing";
  return "Damaged";
}

/** The toggle's label for one notice, which says what the next press does. */
export function noticeButtonLabel(name: string, shown: boolean): string {
  return shown ? `Hide licence text for ${name}` : `Show licence text for ${name}`;
}

/** What a notice shows in place of its text when the text is not on disk, so a missing text is never an empty page. */
export function missingNoticeText(notice: LicenceNotice): string {
  const where =
    notice.origin === "app"
      ? "the app's installed files"
      : "the model folder (downloading the AI model puts it back)";
  return `The licence text ${notice.name} is missing from ${where}, so it cannot be shown.`;
}

/** The Terms section's text when the DM has written no terms yet. Plain wording; the app ships no legal text. */
export function termsPlaceholder(): string {
  return `No end-user terms have been added yet. The DM adds them as a plain text file named ${TERMS_FILE_NAME} in the app data folder, and this section then shows them.`;
}
