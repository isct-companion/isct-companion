import { useState } from "react";
import { t } from "../../i18n";
import {
  MoreToggle,
  SegmentedControl,
  Tag,
  UiButton,
} from "../../components/ui";
import type { RecentItem, RecentKind } from "../../generated/persistence";

/** Rows shown before the rest fold. */
const FOLDED = 3;

/** Today's new grades and materials. Notifications have no source in Core yet,
 * so their tab is drawn but cannot be chosen. */
export function TodayRecent({
  items,
  open,
  openTask,
  markSeen,
  markAllSeen,
}: {
  /** Core's unopened items, newest first. */
  items: readonly RecentItem[];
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
    <section
      className="todaySection"
      aria-label={t("today.new")}
      data-today-section="recent"
    >
      <header>
        <h2>{t("today.new")}</h2>
        <SegmentedControl
          size="xs"
          aria-label={t("today.new")}
          value="mine"
          onChange={() => {}}
          data={[
            { value: "mine", label: t("today.mine") },
            {
              value: "notices",
              label: t("common.notifications"),
              disabled: true,
            },
          ]}
        />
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
