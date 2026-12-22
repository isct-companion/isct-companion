import { DueChip } from "../../components/DueChip";
import { GROUP_LABELS } from "../../components/assignments/AssignmentGroupList";
import { ContextMenu, EmptyState, UiButton } from "../../components/ui";
import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import type { TaskView } from "../../platform/core-query";
import { openWork, workActions, type HideAssignment } from "./open-work";

type Work = ReturnType<typeof openWork>;
type Group = Work[number]["group"];

/** The assignment to do first, beside a ring of everything still open. */
export function WorkCard({
  data,
  tasks,
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  tasks: TaskView;
  openTask: (assignmentId: string) => void;
  hideAssignment: HideAssignment;
  /** Lectures' full assignment list. */
  openAssignments: () => void;
}) {
  const work = openWork(data, tasks);
  const first = work.at(0);
  return (
    <section
      className="leadCard"
      aria-label={t("common.assignments")}
      data-today-section="assignments"
    >
      <header className="leadState">
        <h2>{t("common.assignments")}</h2>
        <UiButton className="textButton" onClick={openAssignments}>
          {t("common.allAssignments")} ›
        </UiButton>
      </header>
      {first ? (
        <div className="workLead">
          <WorkRing work={work} />
          <ContextMenu
            actions={workActions(first.assignment.id, hideAssignment)}
          >
            <UiButton
              className="workFirst"
              onClick={() => openTask(first.assignment.id)}
            >
              <b>{first.assignment.title}</b>
              <span className="leadMeta">
                {first.deadline && (
                  <DueChip due={first.deadline} locale={data.settings.locale} />
                )}
                {first.course && <small>{first.course.title}</small>}
              </span>
            </UiButton>
          </ContextMenu>
        </div>
      ) : (
        <EmptyState compact>{t("widget.noAssignments")}</EmptyState>
      )}
    </section>
  );
}

/** How many are open, and how much of that is overdue or due by tomorrow. */
function WorkRing({ work }: { work: Work }) {
  const count = (...names: Group[]) =>
    work.filter(({ group }) => names.includes(group)).length;
  const label = (Object.keys(GROUP_LABELS) as Group[])
    .filter((name) => count(name) > 0)
    .map((name) =>
      [
        t(name === "past" ? "common.overdue" : GROUP_LABELS[name]),
        count(name),
      ].join(" "),
    )
    .join(" · ");
  const late = count("past");
  const soon = count("today", "tomorrow");
  // A sliver of the ring shows between two bands.
  const gap = work.length / 60;
  const arc = (band: "late" | "soon", from: number, length: number) =>
    length > 0 && (
      <circle
        className={band}
        cx="28"
        cy="28"
        r="24"
        pathLength={work.length}
        strokeDasharray={`${length === work.length ? length : length - gap} ${work.length}`}
        strokeDashoffset={-from}
      />
    );
  return (
    <span className="workRing" role="img" aria-label={label} title={label}>
      <svg viewBox="0 0 56 56" aria-hidden="true">
        <circle cx="28" cy="28" r="24" />
        {arc("late", 0, late)}
        {arc("soon", late, soon)}
      </svg>
      <b>{work.length}</b>
    </span>
  );
}
