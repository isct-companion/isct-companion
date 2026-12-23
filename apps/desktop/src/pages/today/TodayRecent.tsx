import { useState } from "react";
import { t } from "../../i18n";
import { MoreToggle, Tag, UiButton } from "../../components/ui";
import type { RecentItem, RecentKind } from "../../generated/persistence";
import { relativeTimeAgo } from "../../i18n/locale";

/** Rows shown before the rest fold. */
const FOLDED = 5;

/** Today's new grades and materials. Notifications join them once Core has a
 * source for them; until then there is nothing to switch to. */
export function TodayRecent({
  items,
  now,
  locale,
  open,
  openTask,
  markSeen,
  markAllSeen,
}: {
  /** Core's unopened items, newest first. */
  items: readonly RecentItem[];
  now: string;
  locale: string;
  open: (courseId: string) => void;
  openTask: (assignmentId: string) => void;
  /** Absent when the workspace is read-only: rows only open. */
  markSeen?: (list: RecentKind, id: string) => void;
  markAllSeen?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  if (items.length === 0) return null;
  const row = (item: RecentItem) => {
    const grade = item.type === "grade";
    const id = grade ? item.assignmentId : item.materialId;
    const title = grade
      ? [item.title, item.grade].filter(Boolean).join(" · ")
      : item.title;
    // A teacher may give two files one name: the lesson and the time tell
    // them apart where they can.
    const where = [
      item.courseTitle,
      !grade && item.sectionLabel,
      !grade && item.updatedAt && relativeTimeAgo(item.updatedAt, now, locale),
    ]
      .filter(Boolean)
      .join(" · ");
    return (
      <div className="dueRow" key={`${item.type}:${id}`}>
        <i style={{ background: item.color ?? "var(--muted)" }} />
        <UiButton
          className="dueAssignment"
          onClick={() => {
            markSeen?.(item.type, id);
            if (grade) openTask(id);
            else open(item.courseId);
          }}
        >
          <span>
            <b>{title}</b>
            {where && <small>{where}</small>}
          </span>
          <Tag tone={grade ? "ok" : "neutral"}>
            {t(grade ? "common.graded" : "today.material")}
          </Tag>
        </UiButton>
      </div>
    );
  };
  return (
    <section
      className="todaySection"
      aria-label={t("today.new")}
      data-today-section="recent"
    >
      <header>
        <h2>{t("today.new")}</h2>
        {markAllSeen && (
          <UiButton className="textButton" onClick={markAllSeen}>
            {t("today.markAllAsRead")}
          </UiButton>
        )}
      </header>
      <div className="dueList">
        {(expanded ? items : items.slice(0, FOLDED)).map(row)}
      </div>
      {items.length > FOLDED && (
        <MoreToggle
          open={expanded}
          count={items.length - FOLDED}
          onToggle={() => setExpanded((value) => !value)}
        />
      )}
    </section>
  );
}
