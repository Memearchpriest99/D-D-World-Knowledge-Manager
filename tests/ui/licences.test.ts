// Pins what the Licences section says for each component and notice, and the Terms placeholder (ticket 32, ADR 0013
// condition 4). Pure logic: the wording is the app's own, and it ships no legal text beyond the notices.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  TERMS_FILE_NAME,
  licenceLine,
  noticeButtonLabel,
  missingNoticeText,
  noticeStatusText,
  termsPlaceholder,
  type LicenceComponent,
  type LicenceNotice,
} from "../../src/licences.ts";

const notice = (over: Partial<LicenceNotice> = {}): LicenceNotice => ({
  origin: "folder",
  path: "models/LICENSE-x.txt",
  name: "LICENSE-x.txt",
  licence: "Apache-2.0",
  source: null,
  provenance: null,
  status: "present",
  ...over,
});

const component = (over: Partial<LicenceComponent> = {}): LicenceComponent => ({
  name: "Qwen3.5 2B (Q4_K_M)",
  licences: ["Apache-2.0"],
  source: null,
  notices: [notice()],
  ...over,
});

test("a component's licence line names every licence its files carry, in order", () => {
  assert.equal(
    licenceLine(component({ licences: ["MIT", "Apache-2.0 WITH LLVM-exception"] })),
    "Licence: MIT, Apache-2.0 WITH LLVM-exception",
  );
});

test("a component with no recorded licence says so rather than showing an empty line", () => {
  assert.equal(licenceLine(component({ licences: [] })), "Licence: not recorded");
});

test("each notice status has its own word, and damage is named as damage", () => {
  assert.equal(noticeStatusText(notice({ status: "present" })), "Present");
  assert.equal(noticeStatusText(notice({ status: "missing" })), "Missing");
  assert.equal(noticeStatusText(notice({ status: "damaged" })), "Damaged");
});

test("a missing notice explains itself instead of showing an empty page", () => {
  const folderText = missingNoticeText(notice({ status: "missing", origin: "folder", name: "LICENSE-x.txt" }));
  assert.match(folderText, /missing/i);
  assert.match(folderText, /LICENSE-x\.txt/);
  const appText = missingNoticeText(notice({ status: "missing", origin: "app", name: "OFL-1.1.txt" }));
  assert.match(appText, /missing/i);
  assert.match(appText, /OFL-1\.1\.txt/);
});

test("the Terms placeholder says no terms exist yet and names the file the DM adds", () => {
  assert.equal(TERMS_FILE_NAME, "end-user-terms.txt");
  const text = termsPlaceholder();
  assert.match(text, /No end-user terms have been added/);
  assert.match(text, /end-user-terms\.txt/);
  assert.match(text, /app data folder/);
});

test("a notice's toggle says what the next press does", () => {
  assert.equal(noticeButtonLabel("LICENSE-x.txt", false), "Show licence text for LICENSE-x.txt");
  assert.equal(noticeButtonLabel("LICENSE-x.txt", true), "Hide licence text for LICENSE-x.txt");
});
