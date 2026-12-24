import { useEffect, useState } from "react";
import { desktopBridge } from "../../platform/native";
import { schoolWebExit } from "../../platform/school-web-exit";
import type { SchoolSite } from "../../generated/persistence";
import type { SchoolWebPage } from "../../platform/desktop-bridge";
import { schoolWebBounds } from "../../platform/school-web-bounds";

/**
 * The page Core says the person sees of `site`, for every surface that shows
 * its view. The listener is registered before the snapshot is read, so no
 * change falls between the two; of the snapshot and the events, the highest
 * revision wins. Effects end while the surface is hidden (`<Activity>`), and
 * coming back reads the snapshot again.
 */
export function useSchoolWebPage(site: SchoolSite | undefined) {
  const [page, setPage] = useState<SchoolWebPage>();
  useEffect(() => {
    const bridge = desktopBridge;
    if (!site || !bridge?.onSchoolWebPage || !bridge.schoolWebPage) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const keep = (next: SchoolWebPage) => {
      if (disposed || next.site !== site) return;
      setPage((current) =>
        current?.site === site && current.revision >= next.revision
          ? current
          : next,
      );
    };
    void bridge
      .onSchoolWebPage(keep)
      .then((dispose) => {
        if (disposed) return dispose();
        unlisten = dispose;
        return bridge.schoolWebPage!(site).then(keep);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [site]);
  return page?.site === site ? page : undefined;
}

/** What can start or end a movement of the view's place on the page. An
 * animation with a delay is announced again when it begins to move, and its
 * end corrects one that crept too slowly to keep the frames going. */
const MOVES = [
  "resize",
  "scroll",
  "transitionrun",
  "transitionstart",
  "transitionend",
  "transitioncancel",
  "animationstart",
  "animationend",
  "animationcancel",
] as const;

/** Frames without a change after which the view counts as at rest. */
const RESTING_FRAMES = 10;

/**
 * Keeps the open native school view over `element` wherever it actually is.
 * A resize is not the only way it moves (a pane slides in, the page enters,
 * a list scrolls), so while something may be moving its rectangle is read
 * every frame and sent when it changed; at rest no frame runs. `element` fills
 * what its siblings leave, so a notice above it or a pane beside it resizes
 * it. A send that failed is tried again within the same frames and at the
 * next movement. Returns the stop.
 */
export function followBounds(element: HTMLElement) {
  let seen = "";
  let sent = "";
  let resting = 0;
  let frame = 0;
  const follow = () => {
    const next = schoolWebBounds(element.getBoundingClientRect(), window);
    const key = JSON.stringify(next);
    // Nothing is sent while the app hides the view; wait for that to settle.
    const leaving = schoolWebExit.pending;
    resting = key === seen && !leaving ? resting + 1 : 0;
    seen = key;
    if (key !== sent && !leaving) {
      sent = key;
      void desktopBridge?.setSchoolWebBounds?.(next).catch(() => (sent = ""));
    }
    frame = resting < RESTING_FRAMES ? requestAnimationFrame(follow) : 0;
  };
  const wake = () => {
    resting = 0;
    frame ||= requestAnimationFrame(follow);
  };

  const listening = new AbortController();
  const { signal } = listening;
  for (const move of MOVES)
    window.addEventListener(move, wake, { capture: true, signal });
  const resized = new ResizeObserver(wake);
  resized.observe(element);
  // Another display scale moves the physical bounds (`schoolWebBounds`) even
  // when the page's own size stays; each query reports leaving one scale.
  const watchScale = () =>
    window
      .matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`)
      .addEventListener(
        "change",
        () => {
          wake();
          watchScale();
        },
        { once: true, signal },
      );
  watchScale();
  wake();
  return () => {
    listening.abort();
    resized.disconnect();
    cancelAnimationFrame(frame);
  };
}

/** The rectangle `element` gives the native view now, for opening it. */
export const boundsOf = (element: HTMLElement | null) =>
  element
    ? schoolWebBounds(element.getBoundingClientRect(), window)
    : undefined;
