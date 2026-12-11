import { Component, type ErrorInfo, type ReactNode } from "react";
import { logUiError } from "./diagnostics";

// Catches a render error, writes it to the log (with the component stack) and shows a short message
// instead of a blank window.
export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    logUiError("ui.render-error", error, info.componentStack ?? undefined);
  }

  render() {
    if (this.state.failed) {
      return (
        <main className="start">
          <h1>Something went wrong</h1>
          <p role="alert">
            The screen hit an error and was stopped. Your World is saved. Restart the app; the error is in the
            log, and you can export a diagnostic bundle from the start screen.
          </p>
        </main>
      );
    }
    return this.props.children;
  }
}
