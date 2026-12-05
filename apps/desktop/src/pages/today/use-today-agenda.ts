import { useEffect, useEffectEvent } from "react";
import type { TodayAgenda } from "../../generated/persistence";
import { scheduleAnswers } from "../../platform/core-query";
import { desktopBridge } from "../../platform/native";
import { wallNow } from "../../platform/use-clock";
import { useViewQuery } from "../../platform/view-query";

export function useTodayAgenda(date: string | null, active: boolean) {
  const state = useViewQuery(
    ["schedule", "todayAgenda", date],
    async () => {
      const answer = await scheduleAnswers<[TodayAgenda]>([
        { kind: "todayAgenda", date, now: new Date(wallNow()).toISOString() },
      ]);
      return { ...answer, value: answer.value[0] };
    },
    active,
  );
  const { error, pending, retry, value } = state;
  const nextBoundary = value?.nextBoundary;
  const refresh = useEffectEvent(() => retry?.());
  useEffect(() => {
    if (!active || pending || error || !nextBoundary) return;
    return desktopBridge?.subscribeDeadline?.({ at: nextBoundary }, refresh);
  }, [active, error, nextBoundary, pending]);
  return state;
}
