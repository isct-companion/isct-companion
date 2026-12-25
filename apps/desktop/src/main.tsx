import React from "react";
import { createRoot } from "react-dom/client";
import { PageErrorBoundary } from "./app/PageErrorBoundary";
import "./styles.css";
// Opt in with VITE_INTERACTION_TRACE=1 yarn desktop:dev (see app/interaction-trace.ts).
if (import.meta.env.ISCT_INTERACTION_TRACE)
  void import("./app/interaction-trace").then(({ installInteractionTrace }) =>
    installInteractionTrace(),
  );
// The webview's own menu offers browser actions (Back, Reload, Save as,
// Print) that mean nothing in the app. Keep it where it edits or copies
// text, and in dev builds for Inspect Element. Our own menus (Radix
// ContextMenu) handle the event first, at the React root.
if (!import.meta.env.DEV)
  document.addEventListener("contextmenu", (event) => {
    const target = event.target as HTMLElement;
    const editable = target.closest("input, textarea, [contenteditable]");
    if (!editable && window.getSelection()?.isCollapsed !== false)
      event.preventDefault();
  });
// Ignore files dropped outside our own drop areas and real file inputs so
// they never navigate the main webview.
const dragCarriesFiles = (event: DragEvent) =>
  Boolean(event.dataTransfer?.types.includes("Files"));
const isFileInput = (target: EventTarget | null) =>
  target instanceof HTMLInputElement && target.type === "file";
for (const kind of ["dragover", "drop"] as const)
  window.addEventListener(kind, (event) => {
    if (
      event.defaultPrevented ||
      !dragCarriesFiles(event) ||
      isFileInput(event.target)
    )
      return;
    event.preventDefault();
    if (kind === "dragover" && event.dataTransfer)
      event.dataTransfer.dropEffect = "none";
  });
const root = createRoot(document.getElementById("root")!);
void Promise.all([import("./app/App"), import("./app/WindowControls")]).then(
  ([{ default: App }, { WindowControls }]) =>
    root.render(
      <React.StrictMode>
        <PageErrorBoundary name="app">
          <App />
        </PageErrorBoundary>
        {/* Outside the boundary: a crashed page still leaves a window that
            can be closed. */}
        <WindowControls />
      </React.StrictMode>,
    ),
);
