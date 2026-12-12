import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { AiProvider } from "./AiPanel";
import { CloseFlush } from "./CloseFlush";
import { FlushProvider } from "./FlushContext";
import { ErrorBoundary } from "./ErrorBoundary";
import { installErrorLogging } from "./diagnostics";
import { createFlushRegistry } from "./flush";
import "./tokens.css";
import "./fonts.css";
import "./scrollFrame.css";
import "./styles.css";

const flushes = createFlushRegistry();
installErrorLogging();

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <FlushProvider registry={flushes}>
        <AiProvider>
          <App />
        </AiProvider>
        <CloseFlush />
      </FlushProvider>
    </ErrorBoundary>
  </React.StrictMode>,
);
