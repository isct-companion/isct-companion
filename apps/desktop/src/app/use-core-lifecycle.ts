import { useEffect } from "react";
import { everythingChanged } from "@app/api/query-client";
import { tokyoToday } from "@app/lib/clock";
import { resyncClock, subscribeClock } from "@app/hooks/use-clock";

const today = () => tokyoToday();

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
