import { useEffect } from "react";
import type { TodayAgenda } from "../../generated/persistence";
import { scheduleAnswers } from "../../platform/core-query";
import { wallNow } from "../../platform/use-clock";
import { useViewQuery } from "../../platform/view-query";

export function useTodayAgenda(date: string | null, active: boolean) {
  const state = useViewQuery(
    ["schedule", "todayAgenda", date],
    () =>
      scheduleAnswers<[TodayAgenda]>([
        { kind: "todayAgenda", date, now: new Date(wallNow()).toISOString() },
      ]),
    active,
  );
  const { error, pending, retry } = state;
  const value = state.value?.[0];
  const nextBoundary = value?.nextBoundary;
  useEffect(() => {
    if (!active || pending || error || !retry || !nextBoundary) return;
    const timer = setTimeout(
      retry,
      Math.max(0, Date.parse(nextBoundary) - wallNow()),
    );
    return () => clearTimeout(timer);
  }, [active, error, nextBoundary, pending, retry]);
  return { ...state, value };
}
