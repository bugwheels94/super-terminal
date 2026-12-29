import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App.tsx";
import "./index.css";
import { QueryClientProvider } from "@tanstack/react-query";
import { queryClient } from "./utils/query";
import { HashRouter } from "react-router-dom";
import { loadTerminalEngine } from "./utils/Terminal";

// Terminal views need the engine (WebAssembly) loaded before they are created.
loadTerminalEngine()
  .catch((e) => console.error("Could not load the terminal engine", e))
  .then(() =>
    ReactDOM.createRoot(document.getElementById("root")!).render(
      <React.StrictMode>
        <QueryClientProvider client={queryClient}>
          <HashRouter>
            <App />
          </HashRouter>
        </QueryClientProvider>
      </React.StrictMode>,
    ),
  );
