import { useEffect } from "react";
import { scheduleAnswers } from "@app/api/core-query";
import { wallNow, nowIso } from "@app/lib/clock";
import { useViewQuery } from "@app/api/view-query";

export function useTodayAgenda(date: string | null, active: boolean) {
  const state = useViewQuery(
    ["schedule", "todayAgenda", date],
    () => scheduleAnswers([{ kind: "todayAgenda", date, now: nowIso() }]),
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
