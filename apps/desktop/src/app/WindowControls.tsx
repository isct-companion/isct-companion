import clsx from "clsx";
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import { t } from "@app/i18n";
import { nativeOs } from "@app/api/desktop-bridge";
import styles from "./window-controls.module.scss";
import { UnstyledButton } from "@mantine/core";

/**
 * The caption glyphs Windows draws on its own windows, from Segoe Fluent
 * Icons (Windows 11; Segoe MDL2 Assets on Windows 10 has the same code
 * points). Tauri has no overlay title bar on Windows (lib.rs drops the
 * frame), so these buttons stand in for the system's.
 */
const glyph = {
  minimize: "",
  maximize: "",
  restore: "",
  close: "",
};

/** Minimize, Maximize and Close at the window's top right, on Windows only:
 * macOS keeps its own traffic lights in the same row. */
export function WindowControls() {
  return nativeOs() === "windows" ? <CaptionButtons /> : null;
}

function CaptionButtons() {
  const maximized = useMaximized();
  useCaptionClearance();
  const window = getCurrentWindow();
  const resize = maximized ? "app.restoreWindow" : "app.maximizeWindow";
  return (
    <div className={styles.windowControls} data-window-controls>
      <UnstyledButton
        className={styles.windowButton}
        tabIndex={-1}
        aria-label={t("app.minimizeWindow")}
        title={t("app.minimizeWindow")}
        onClick={() => void window.minimize()}
      >
        {glyph.minimize}
      </UnstyledButton>
      <UnstyledButton
        className={styles.windowButton}
        tabIndex={-1}
        aria-label={t(resize)}
        title={t(resize)}
        onClick={() => void window.toggleMaximize()}
      >
        {maximized ? glyph.restore : glyph.maximize}
      </UnstyledButton>
      <UnstyledButton
        tabIndex={-1}
        className={clsx(styles.windowButton, styles.windowClose)}
        aria-label={t("common.close")}
        title={t("common.close")}
        // Goes through CloseRequested, so the person's choice for closing
        // the window (window_close.rs) still applies.
        onClick={() => void window.close()}
      >
        {glyph.close}
      </UnstyledButton>
    </div>
  );
}

/** Whether the window fills the screen, for the Maximize/Restore glyph. */
function useMaximized() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const window = getCurrentWindow();
    let current = true;
    const sync = () =>
      void window
        .isMaximized()
        .then((value) => current && setMaximized(value))
        .catch(() => undefined);
    sync();
    const unlisten = window.onResized(sync);
    return () => {
      current = false;
      void unlisten.then((stop) => stop());
    };
  }, []);
  return maximized;
}

/**
 * Marks the title rows the caption buttons sit over (`data-under-caption`),
 * so their content ends before the buttons; a crashed page's banner
 * (PageErrorBoundary) takes the title row's place and counts as one. Which
 * column reaches the window's right edge depends on the page, its open panes
 * and their widths, so the rows are measured rather than listed.
 */
function useCaptionClearance() {
  useEffect(() => {
    let frame = 0;
    const mark = () => {
      frame = 0;
      const buttons = document.querySelector("[data-window-controls]");
      if (!buttons) return;
      const caption = buttons.getBoundingClientRect();
      for (const row of document.querySelectorAll<HTMLElement>(
        "[data-title-row]",
      )) {
        const box = row.getBoundingClientRect();
        row.toggleAttribute(
          "data-under-caption",
          box.width > 0 &&
            box.top < caption.bottom &&
            box.bottom > caption.top &&
            box.right > caption.left,
        );
      }
    };
    const schedule = () => {
      frame ||= requestAnimationFrame(mark);
    };
    // Pages, panes and splitters change the rows through the DOM; the
    // attribute this sets is not watched, so marking never loops.
    const changes = new MutationObserver(schedule);
    changes.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["class", "style", "hidden"],
    });
    addEventListener("resize", schedule);
    schedule();
    return () => {
      changes.disconnect();
      removeEventListener("resize", schedule);
      cancelAnimationFrame(frame);
    };
  }, []);
}
