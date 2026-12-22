import { useState, type CSSProperties, type ReactNode } from "react";
import { ErrorBanner, Skeleton, cx } from "../../components/ui";
import { t } from "../../i18n";

/** The day a part of Today shows: today until another is chosen. `slide` is
 * the side the last choice came from. */
export function useDayChoice(today: string) {
  const [choice, setChoice] = useState<{ date?: string; slide: number }>({
    slide: 0,
  });
  const date = choice.date ?? today;
  return {
    date,
    slide: choice.slide,
    choose: (next: string) =>
      next !== date &&
      setChoice({
        // Today is no choice: the day keeps following the clock.
        date: next === today ? undefined : next,
        slide: next > date ? 1 : -1,
      }),
  };
}

/** One day's content, sliding in from the side it was stepped to: key it by
 * the day. The first draw and a reload do not move. */
export function DaySlide({
  slide,
  children,
}: {
  slide: number;
  children: ReactNode;
}) {
  return (
    <div
      className={cx(slide !== 0 && "daySlide")}
      style={{ "--slide": slide } as CSSProperties}
    >
      {children}
    </div>
  );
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
