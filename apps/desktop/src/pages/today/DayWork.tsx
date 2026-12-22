import { useEffect, useRef, type ReactNode } from "react";
import { DueChip } from "../../components/DueChip";
import { AssignmentGroupList } from "../../components/assignments/AssignmentGroupList";
import { ContextMenu, UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import { tokyoDate } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import { workActions, type HideAssignment } from "./open-work";

/** Everything still to hand in by its deadline, under the day's sessions.
 * What is due on the day shown stands out. */
export function DayWork({
  data,
  tasks,
  date,
  openTask,
  hideAssignment,
  children,
}: {
  data: Workspace;
  tasks: TaskView;
  date: string;
  openTask: (assignmentId: string) => void;
  hideAssignment: HideAssignment;
  /** What follows in the same scroll. */
  children?: ReactNode;
}) {
  const courses = new Map(data.courses.map((course) => [course.id, course]));
  const host = useRef<HTMLDivElement>(null);
  const shown = useRef(date);
  // Another day brings what is due on it into view.
  useEffect(() => {
    if (shown.current === date) return;
    shown.current = date;
    host.current
      ?.querySelector(".dueRow.onDay")
      ?.scrollIntoView({ block: "nearest" });
  }, [date]);
  return (
    <div className="dayWork" ref={host}>
      <section
        className="todaySection"
        aria-label={t("common.assignments")}
        data-today-section="work"
      >
        <header>
          <h2>{t("common.assignments")}</h2>
        </header>
        <AssignmentGroupList
          groups={tasks.today}
          assignments={new Map(data.assignments.map((item) => [item.id, item]))}
          // Core keeps handed-in work out of Today's groups.
          completed={() => false}
          empty={t("widget.noAssignments")}
          row={({ id, courseId, title }) => {
            const course = courses.get(courseId);
            const due = tasks.deadlines?.[id];
            return (
              <ContextMenu key={id} actions={workActions(id, hideAssignment)}>
                <div
                  className={cx(
                    "dueRow",
                    due && tokyoDate(new Date(due.at)) === date && "onDay",
                  )}
                >
                  <i style={{ background: course?.color ?? "var(--muted)" }} />
                  <UiButton
                    className="dueAssignment"
                    onClick={() => openTask(id)}
                  >
                    <span>
                      <b>{title}</b>
                      {course && <small>{course.title}</small>}
                    </span>
                    {due && <DueChip due={due} locale={data.settings.locale} />}
                  </UiButton>
                </div>
              </ContextMenu>
            );
          }}
        />
      </section>
      {children}
    </div>
  );
}
