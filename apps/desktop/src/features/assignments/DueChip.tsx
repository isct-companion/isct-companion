import { useEffect, useState } from "react";
import { useIntersectionObserver } from "usehooks-ts";
import type { TaskDeadlineView } from "../../generated/persistence";
import { countdownText } from "../../lib/deadline-text";
import { formatJst } from "../../lib/civil-date";
import { t } from "../../i18n";
import { scheduleQuery } from "../../api/core-query";
import { wallNow } from "../../lib/clock";
import { Badge } from "@mantine/core";
import { type BadgeColor } from "../../components/ui";

/** Core supplies each display and its next refresh instant. */
export function DueChip({
  due,
  submitted = false,
  brief = false,
  locale,
}: {
  due: TaskDeadlineView;
  submitted?: boolean;
  /** Whole days only while days are left: the date stands beside it. */
  brief?: boolean;
  locale: string;
}) {
  const { ref, isIntersecting } = useIntersectionObserver();
  const [refresh, setRefresh] = useState<{
    initial: TaskDeadlineView;
    view: TaskDeadlineView;
  }>();
  const view = refresh?.initial === due ? refresh.view : due;
  useEffect(() => {
    if (submitted || !isIntersecting || !view.nextChangeAt) return;
    let cancelled = false;
    const timer = setTimeout(
      () => {
        void scheduleQuery({
          kind: "deadlineDisplay",
          at: view.at,
          now: new Date(wallNow()).toISOString(),
        }).then(
          (next) => {
            if (!cancelled) setRefresh({ initial: due, view: next });
          },
          () => undefined,
        );
      },
      Math.max(1, Date.parse(view.nextChangeAt) - wallNow()),
    );
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [due, isIntersecting, submitted, view]);

  const tone = submitted
    ? "done"
    : view.state === "overdue"
      ? "overdue"
      : view.countdownTone;
  return (
    <Badge
      ref={ref}
      component="time"
      color={dueRole(tone)}
      data-due={tone}
      title={t("course.dueDate", {
        date: formatJst(view.at, locale, {
          date: true,
          time: true,
        }),
      })}
    >
      {submitted ? t("common.submitted") : countdownText(view, locale, brief)}
    </Badge>
  );
}

const dueRole = (tone: string): BadgeColor => {
  if (tone === "done") return "ok";
  if (tone === "overdue" || tone === "urgent") return "danger";
  return tone === "soon" ? "warn" : "muted";
};
