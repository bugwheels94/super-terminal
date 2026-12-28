import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App.tsx";
import "./index.css";
import { ReactQueryPlusProvider } from "./utils/reactQueryPlus/provider";
import { HashRouter } from "react-router-dom";
import { loadTerminalEngine } from "./utils/Terminal";

// Terminal views need the engine (WebAssembly) loaded before they are created.
loadTerminalEngine()
  .catch((e) => console.error("Could not load the terminal engine", e))
  .then(() =>
    ReactDOM.createRoot(document.getElementById("root")!).render(
      <React.StrictMode>
        <ReactQueryPlusProvider>
          <HashRouter>
            <App />
          </HashRouter>
        </ReactQueryPlusProvider>
      </React.StrictMode>,
    ),
  );
