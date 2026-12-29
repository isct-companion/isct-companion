import { useSyncExternalStore } from "react";
import { MINUTE, minuteNow, wallNow } from "@app/lib/clock";

// One clock for the whole shell. The snapshot is read from the wall clock on
// every render, so no component can hold a stale minute (a page kept alive by
// `<Activity>` or a throttled timer); the timer only wakes subscribers when
// the minute turns.
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setTimeout> | undefined;

function notify() {
  for (const listener of listeners) listener();
}

function arm() {
  clearTimeout(timer);
  timer = listeners.size
    ? setTimeout(
        () => {
          notify();
          arm();
        },
        MINUTE - (wallNow() % MINUTE),
      )
    : undefined;
}

/** Wakes `listener` on each minute boundary until unsubscribed. */
export function subscribeClock(listener: () => void) {
  listeners.add(listener);
  arm();
  return () => {
    listeners.delete(listener);
    arm();
  };
}

const unsubscribed = () => () => {};

/** Re-renders every subscriber now. The lifecycle hook calls it when the
 * window comes back, since a hidden window's timers may not have fired. */
export function resyncClock() {
  notify();
  arm();
}

/** A stable shell clock fact. Core owns every decision derived from it.
 * It re-renders on each minute boundary while active. */
export function useClock(active = true): string {
  return useSyncExternalStore(
    active ? subscribeClock : unsubscribed,
    minuteNow,
  );
}
