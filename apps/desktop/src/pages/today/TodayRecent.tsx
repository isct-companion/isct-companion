import { useState } from "react";
import { t } from "../../i18n";
import { Tag, UiButton } from "../../components/ui";
import type { RecentItem, RecentKind } from "../../generated/persistence";

/**
 * Today's new grades and materials, as the phones' Today shows them: Core's
 * first few and the rest in a fold. Opening one records it as seen, and
 * "Mark all as read" records every one.
 */
export function TodayRecent({
  first,
  more,
  open,
  openTask,
  markSeen,
  markAllSeen,
}: {
  first: readonly RecentItem[];
  more: readonly RecentItem[];
  open: (courseId: string) => void;
  openTask: (assignmentId: string) => void;
  /** Absent when the workspace is read-only: rows only open. */
  markSeen?: (list: RecentKind, id: string) => void;
  markAllSeen?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  if (first.length === 0) return null;
  const row = (item: RecentItem) => {
    const grade = item.type === "grade";
    const id = grade ? item.assignmentId : item.materialId;
    const title = grade
      ? [item.title, item.grade].filter(Boolean).join(" · ")
      : item.title;
    return (
      <div className="dueRow" key={`${item.type}:${id}`}>
        <i style={{ background: item.color ?? "var(--muted)" }} />
        <UiButton
          className="dueAssignment"
          onClick={() => {
            markSeen?.(item.type, id);
            if (grade) openTask(id);
            else if (item.courseId) open(item.courseId);
          }}
        >
          <span>
            <b>{title}</b>
            {item.courseTitle && <small>{item.courseTitle}</small>}
          </span>
          <Tag tone={grade ? "ok" : "neutral"}>
            {t(grade ? "common.graded" : "today.material")}
          </Tag>
        </UiButton>
      </div>
    );
  };
  return (
    <section className="todaySection" aria-label={t("today.new")}>
      <header>
        <h2>{t("today.new")}</h2>
        {markAllSeen && (
          <UiButton className="textButton" onClick={markAllSeen}>
            {t("today.markAllAsRead")}
          </UiButton>
        )}
      </header>
      <div className="dueList">
        {first.map(row)}
        {expanded && more.map(row)}
      </div>
      {more.length > 0 && (
        <UiButton
          className="textButton moreToggle"
          onClick={() => setExpanded((value) => !value)}
        >
          {expanded
            ? t("common.showLess")
            : t("common.countMore", { count: more.length })}
        </UiButton>
      )}
    </section>
  );
}
