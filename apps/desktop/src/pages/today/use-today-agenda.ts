import { useEffect } from "react";
import { scheduleAnswers, type TodayAgenda } from "../../platform/core-query";
import { wallNow } from "../../platform/use-clock";
import { useViewQuery } from "../../platform/view-query";

/** Core's Today for the civil date `today`, read again when it next changes.
 * Yesterday's answer is no answer: a window that slept past midnight waits
 * for the new day. */
export function useTodayAgenda(today: string, active: boolean) {
  const { value, error, pending, retry } = useViewQuery(
    ["schedule", "todayAgenda"],
    () =>
      scheduleAnswers<[TodayAgenda]>([
        {
          kind: "todayAgenda",
          date: null,
          now: new Date(wallNow()).toISOString(),
        },
      ]),
    active,
  );
  const answer = value?.[0];
  const nextBoundary = answer?.nextBoundary;
  useEffect(() => {
    if (!active || pending || error || !retry || !nextBoundary) return;
    const timer = setTimeout(
      retry,
      Math.max(0, Date.parse(nextBoundary) - wallNow()),
    );
    return () => clearTimeout(timer);
  }, [active, error, nextBoundary, pending, retry]);
  const agenda = answer?.today === today ? answer : undefined;
  return {
    agenda,
    loading: pending && !agenda,
    // A failed read with nothing cached is not an empty day.
    failed: !agenda && !pending ? error : undefined,
    retry,
  };
}
