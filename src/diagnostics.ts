// Front-end side of the local log (ADR 0021). Lines go to the shell's log_ui command, which applies the
// default content rule: strings in fields are logged as a length and a hash, never as text. Pass ids,
// counts and flags in fields, and code-chosen event names (letters, digits, . _ : -).
import { invoke } from "@tauri-apps/api/core";

export type LogLevel = "error" | "warn" | "info" | "debug";

export interface UiError {
  name?: string;
  message?: string;
  stack?: string;
  componentStack?: string;
  thrown?: string;
}

export interface UiEntry {
  level: LogLevel;
  event: string;
  fields?: Record<string, unknown>;
  error?: UiError;
}

// An Error object's name, message and stack are code-written and kept. Anything else that was thrown
// (such as the string a rejected engine command carries, which can quote a Node title) is sent as
// `thrown`, which the log reduces to a length and a hash.
export function describeThrown(thrown: unknown, componentStack?: string): UiError {
  const error: UiError =
    thrown instanceof Error
      ? { name: thrown.name, message: thrown.message, stack: thrown.stack }
      : { thrown: String(thrown) };
  if (componentStack) error.componentStack = componentStack;
  return error;
}

export function errorEntry(event: string, thrown: unknown, componentStack?: string): UiEntry {
  return { level: "error", event, error: describeThrown(thrown, componentStack) };
}

function send(entry: UiEntry): void {
  // Logging must never break the app: a failed log call is dropped.
  void invoke("log_ui", { entry }).catch(() => undefined);
}

/** Logs a user action or a UI event. */
export function logUi(event: string, fields?: Record<string, unknown>): void {
  send({ level: "info", event, fields });
}

export function logUiError(event: string, thrown: unknown, componentStack?: string): void {
  send(errorEntry(event, thrown, componentStack));
}

/** Captures uncaught errors and unhandled promise rejections. Returns a function that removes them. */
export function installErrorLogging(): () => void {
  const onError = (e: ErrorEvent) => logUiError("ui.uncaught-error", e.error ?? e.message);
  const onRejection = (e: PromiseRejectionEvent) => logUiError("ui.unhandled-rejection", e.reason);
  window.addEventListener("error", onError);
  window.addEventListener("unhandledrejection", onRejection);
  return () => {
    window.removeEventListener("error", onError);
    window.removeEventListener("unhandledrejection", onRejection);
  };
}

export interface DiagnosticSettings {
  debug_logging: boolean;
  verbose_ai_logging: boolean;
}

export interface PreviousExit {
  unclean: boolean;
  panicked: boolean;
}

/** The confirmation after a bundle is saved. It names the full path and says nothing was sent anywhere. */
export function bundleNotice(path: string): string {
  return `Saved the diagnostic bundle to ${path}. Nothing was uploaded: send the file yourself if you want to share it.`;
}

/** The prompt shown at launch after a run that did not end cleanly; null when there is nothing to offer. */
export function crashPrompt(previous: PreviousExit): string | null {
  if (previous.panicked) return "The app hit an internal error last time it ran.";
  if (previous.unclean) return "The app did not close properly last time it ran.";
  return null;
}

export const VERBOSE_AI_WARNING =
  "Verbose AI logging writes AI prompts and replies into the log, and they may contain your World's secrets. Leave it off unless you are asked to turn it on, and review a bundle before you send it.";
