import { useState } from "react";
import { t } from "../../i18n";
import { MoreToggle, UiButton } from "../../components/ui";
import type { RecentItem, RecentKind } from "../../generated/persistence";

/** Today's new grades and materials as a small table under the work: Core's
 * first few, the rest in a fold. A row opens what it names. */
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
      <tr key={`${item.type}:${id}`}>
        <td>
          <i style={{ background: item.color ?? "var(--muted)" }} />
        </td>
        <td>
          <UiButton
            className="recentOpen"
            onClick={() => {
              markSeen?.(item.type, id);
              if (grade) openTask(id);
              else open(item.courseId);
            }}
          >
            {title}
          </UiButton>
        </td>
        <td>{item.courseTitle}</td>
        <td className={grade ? "graded" : undefined}>
          {t(grade ? "common.graded" : "today.material")}
        </td>
      </tr>
    );
  };
  return (
    <section className="todaySection todayFeed" aria-label={t("today.new")}>
      <header>
        <h2>{t("today.new")}</h2>
        {markAllSeen && (
          <UiButton className="textButton" onClick={markAllSeen}>
            {t("today.markAllAsRead")}
          </UiButton>
        )}
      </header>
      <table className="recentTable">
        <tbody>
          {first.map(row)}
          {expanded && more.map(row)}
        </tbody>
      </table>
      {more.length > 0 && (
        <MoreToggle
          open={expanded}
          count={more.length}
          onToggle={() => setExpanded((value) => !value)}
        />
      )}
    </section>
  );
}
