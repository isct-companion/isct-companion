import { useEffect } from "react";
import { desktopBridge } from "../platform/native";
import { sendHint } from "../platform/sync-intents";
import { everythingChanged } from "../platform/query-client";
import { resyncClock } from "../platform/use-clock";

/** Shell facts for Core: the page's visibility. The native side reports
 * window focus, system sleep and wake, and the network itself. Coming back to
 * the foreground also resyncs the shell clock, whose timer may not have fired
 * while hidden. */
export function useCoreLifecycle() {
  useEffect(() => {
    const bridged = Boolean(desktopBridge?.syncHint);
    const report = (kind: "foreground" | "background") => {
      if (kind === "foreground") resyncClock();
      if (!bridged) return;
      sendHint({ kind });
      void desktopBridge?.cloudLifecycle?.(kind).catch(() => undefined);
    };
    let away = document.visibilityState === "hidden" || !document.hasFocus();
    const leave = () => {
      away = true;
    };
    const restore = () => {
      if (away) everythingChanged();
      away = false;
      report("foreground");
    };
    const focus = () => {
      if (document.visibilityState !== "hidden") restore();
    };
    const visibility = () => {
      if (document.visibilityState === "visible") restore();
      else {
        leave();
        report("background");
      }
    };
    if (bridged) focus();
    addEventListener("blur", leave);
    addEventListener("focus", focus);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      removeEventListener("blur", leave);
      removeEventListener("focus", focus);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, []);
}
