import { useEffect } from "react";
import { tokyoDate } from "../lib/civil-date";
import { everythingChanged } from "../api/query-client";
import { wallNow } from "../lib/clock";
import { resyncClock, subscribeClock } from "../hooks/use-clock";

const today = () => tokyoDate(new Date(wallNow()));

/** Keeps the page current with the clock: a return to front resyncs it, since
 * hidden webviews throttle timers, and a new day in Tokyo refetches every
 * query, since some answers depend on the day without naming it in their key. */
export function useCoreLifecycle() {
  useEffect(() => {
    let day = today();
    const stop = subscribeClock(() => {
      const now = today();
      if (now === day) return;
      day = now;
      everythingChanged();
    });
    addEventListener("focus", resyncClock);
    document.addEventListener("visibilitychange", resyncClock);
    return () => {
      stop();
      removeEventListener("focus", resyncClock);
      document.removeEventListener("visibilitychange", resyncClock);
    };
  }, []);
}
