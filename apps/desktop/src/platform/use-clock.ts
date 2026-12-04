import { desktopBridge } from "./native";
import { useSyncExternalStore } from "react";

const MINUTE = 60_000;

/** The shell's wall clock, in milliseconds. It runs as far ahead of the
 * system clock as Core's does (only in a demo build, whose bootstrap injects
 * the offset), so the page and Core agree on the moment. */
export function wallNow(): number {
  const offset =
    typeof window === "undefined"
      ? undefined
      : window.__ISCT_COMPANION_CLOCK_OFFSET_MS__;
  return Date.now() + (offset ?? 0);
}

/** The current time floored to the minute. Every Core query that takes `now`
 * uses this one clock, so consumers share request keys within a minute. */
export function minuteNow(at = wallNow()): string {
  return new Date(at - (at % MINUTE)).toISOString();
}

// Core owns the minute boundary. One subscription serves all React views.
const listeners = new Set<() => void>();
let stop: (() => void) | undefined;

function notify() {
  for (const listener of listeners) listener();
}

function arm() {
  stop = desktopBridge?.screenWait?.("minute", () => {
    stop = undefined;
    notify();
    if (listeners.size && !stop) arm();
  });
}

export function subscribeClock(listener: () => void) {
  listeners.add(listener);
  if (listeners.size === 1) arm();
  return () => {
    listeners.delete(listener);
    if (!listeners.size) {
      stop?.();
      stop = undefined;
    }
  };
}

export function atScreenTime(at: string, action: () => void) {
  return desktopBridge?.screenWait?.({ at }, action);
}

const unsubscribed = () => () => {};

export const resyncClock = notify;

export function useClock(active = true): string {
  return useSyncExternalStore(
    active ? subscribeClock : unsubscribed,
    minuteNow,
  );
}
