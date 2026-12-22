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

type RecentTab = "mine" | "notices";
/** What a course posts to everyone is a notice; a grade or a file is work. */
const tabOf = (item: RecentItem): RecentTab =>
  item.type === "material" && item.kind === "forum" ? "notices" : "mine";

/** Today's new grades and materials, apart from the courses' notices. */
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
  const [chosen, setChosen] = useState<RecentTab>("mine");
  const [expanded, setExpanded] = useState(false);
  if (items.length === 0) return null;
  const tabs = {
    mine: items.filter((item) => tabOf(item) === "mine"),
    notices: items.filter((item) => tabOf(item) === "notices"),
  };
  // An empty tab cannot be chosen, and reading the last row leaves it.
  const tab = tabs[chosen].length
    ? chosen
    : tabs.mine.length
      ? "mine"
      : "notices";
  const rows = tabs[tab];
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
          {tab === "mine" && (
            <Tag tone={grade ? "ok" : "neutral"}>
              {t(grade ? "common.graded" : "today.material")}
            </Tag>
          )}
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
          value={tab}
          onChange={(next) => {
            setChosen(next as RecentTab);
            setExpanded(false);
          }}
          data={[
            {
              value: "mine",
              label: t("today.mine"),
              disabled: !tabs.mine.length,
            },
            {
              value: "notices",
              label: t("common.notifications"),
              disabled: !tabs.notices.length,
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
        {(expanded ? rows : rows.slice(0, FOLDED)).map(row)}
      </div>
      {rows.length > FOLDED && (
        <MoreToggle
          open={expanded}
          count={rows.length - FOLDED}
          onToggle={() => setExpanded((value) => !value)}
        />
      )}
    </section>
  );
}
