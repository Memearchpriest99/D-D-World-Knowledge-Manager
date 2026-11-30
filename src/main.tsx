import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { CloseFlush } from "./CloseFlush";
import { FlushProvider } from "./FlushContext";
import { createFlushRegistry } from "./flush";
import "./tokens.css";
import "./styles.css";

const flushes = createFlushRegistry();

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <FlushProvider registry={flushes}>
      <App />
      <CloseFlush />
    </FlushProvider>
  </React.StrictMode>,
);
