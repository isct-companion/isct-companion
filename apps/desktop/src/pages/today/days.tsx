import { useState, type ReactNode } from "react";
import { ErrorBanner, Skeleton } from "../../components/ui";
import { t } from "../../i18n";

/** The day a part of Today shows: today until another is chosen. */
export function useDayChoice(today: string) {
  const [chosen, setChosen] = useState<string>();
  const date = chosen ?? today;
  return {
    date,
    // Today is no choice: the day keeps following the clock.
    choose: (next: string) => setChosen(next === today ? undefined : next),
  };
}

/** A schedule read's placeholder, or its failure with a retry, until it
 * answers. */
export function ScheduleRead({
  read,
  rows,
  children,
}: {
  read: { loading: boolean; failed?: string; retry?: () => void };
  /** Placeholder rows. */
  rows: number;
  children: ReactNode;
}) {
  if (read.loading) return <Skeleton count={rows} />;
  if (read.failed)
    return (
      <ErrorBanner onRetry={read.retry} title={read.failed}>
        {t("today.scheduleLoadFailed")}
      </ErrorBanner>
    );
  return children;
}
