// First, so the layer order stands before any other stylesheet.
import "./components/ui/mantine.css";
import React from "react";
import { createRoot } from "react-dom/client";
import { PageErrorBoundary } from "./app/PageErrorBoundary";
import { UiProvider } from "./components/ui";
import "./styles.scss";
// Opt in with VITE_INTERACTION_TRACE=1 yarn desktop:dev (see app/interaction-trace.ts).
if (import.meta.env.ISCT_INTERACTION_TRACE)
  void import("./app/interaction-trace").then(({ installInteractionTrace }) =>
    installInteractionTrace(),
  );
// The webview's own menu offers browser actions (Back, Reload, Save as,
// Print) that mean nothing in the app. Keep it where it edits or copies
// text, and in dev builds for Inspect Element. Our own menus
// (ContextMenu) handle the event first, at the React root.
if (!import.meta.env.DEV)
  document.addEventListener("contextmenu", (event) => {
    const target = event.target as HTMLElement;
    const editable = target.closest("input, textarea, [contenteditable]");
    if (!editable && window.getSelection()?.isCollapsed !== false)
      event.preventDefault();
  });
const root = createRoot(document.getElementById("root")!);
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window))
  // `yarn dev` opened in a browser: every page needs Core.
  void import("./app/DesktopOnly").then(({ DesktopOnly }) =>
    root.render(
      <UiProvider>
        <DesktopOnly />
      </UiProvider>,
    ),
  );
else
  void Promise.all([import("./app/App"), import("./app/WindowControls")]).then(
    ([{ default: App }, { WindowControls }]) =>
      root.render(
        <React.StrictMode>
          <UiProvider>
            <PageErrorBoundary name="app">
              <App />
            </PageErrorBoundary>
            {/* Outside the boundary: a crashed page still leaves a window that
            can be closed. */}
            <WindowControls />
          </UiProvider>
        </React.StrictMode>,
      ),
  );
