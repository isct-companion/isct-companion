import { EyeOff } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { DueChip } from "../../features/assignments/DueChip";
import {
  assignmentRowStatus,
  attentionOrder,
  submissionLabel,
} from "../../lib/academic";
import { t } from "../../i18n";
import { Button, EmptyState, UnstyledButton } from "@mantine/core";
import clsx from "clsx";
import { ContextMenu, MoreToggle, Skeleton } from "../../components/ui";
import { type Assignment, type Workspace } from "../../lib/model";
import { formatJst, jstClock, tokyoDate } from "../../lib/civil-date";
import { type TaskView } from "../../api/core-query";
import styles from "./today.module.scss";

/** Pieces of work shown before the rest fold. */
const SHOWN = 12;

/** The work to hand in, by the day it is due: the date leads as it does in
 * the week beside it, and work due the same day shares it. What is missed
 * comes first, then Core's groups nearest first. */
export function TodayAssignments({
  data,
  taskView,
  tasksLoading,
  tasksReveal,
  selection,
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  taskView?: TaskView;
  tasksLoading: boolean;
  tasksReveal?: string;
  selection?: { assignmentId?: string };
  openTask: (assignmentId: string) => void;
  hideAssignment: (assignmentId: string) => void;
  openAssignments?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const byAssignment = new Map(data.assignments.map((item) => [item.id, item]));
  const ordered = attentionOrder(taskView?.today).flatMap(
    (id) => byAssignment.get(id) ?? [],
  );
  const shown = expanded ? ordered : ordered.slice(0, SHOWN);
  // Neighbours due the same day share one date.
  const days: { day?: string; missed: boolean; items: Assignment[] }[] = [];
  for (const assignment of shown) {
    const due = taskView?.deadlines?.[assignment.id];
    const day = due && tokyoDate(new Date(due.at));
    const missed = due?.state === "overdue";
    const last = days.at(-1);
    if (last && last.day === day && last.missed === missed)
      last.items.push(assignment);
    else days.push({ day, missed, items: [assignment] });
  }
  const row = (assignment: Assignment) => {
    const course = data.courses.find((item) => item.id === assignment.courseId);
    const due = taskView?.deadlines?.[assignment.id];
    const state = taskView?.states?.[assignment.id];
    const { submitted, tone } = assignmentRowStatus(state, due);
    const selected = selection?.assignmentId === assignment.id;
    // Open work is what this list is for; only another status is said.
    const status =
      submitted || assignment.submission !== "open"
        ? submissionLabel(assignment, t, state)
        : undefined;
    return (
      <ContextMenu
        key={assignment.id}
        actions={[
          {
            label: t("common.hide"),
            icon: EyeOff,
            run: () => hideAssignment(assignment.id),
          },
        ]}
      >
        <UnstyledButton
          className={clsx(
            styles.workRow,
            tone && styles[tone],
            selected && styles.selected,
          )}
          style={{ "--course": course?.color } as CSSProperties}
          aria-current={selected ? "true" : undefined}
          onClick={() => openTask(assignment.id)}
        >
          <b>{assignment.title}</b>
          {due && (
            <DueChip
              due={due}
              submitted={submitted}
              brief
              locale={data.settings.locale}
            />
          )}
          <small>
            <i aria-hidden="true" />
            <span>
              {[course?.title ?? "LMS", status].filter(Boolean).join(" · ")}
            </span>
            {/* A deadline at 0:00 ends the night before its date. */}
            {due && <time>{jstClock(new Date(due.at))}</time>}
          </small>
        </UnstyledButton>
      </ContextMenu>
    );
  };
  return (
    <section
      className={clsx(styles.todaySection, styles.dueSection)}
      data-today-section="assignments"
    >
      <header>
        <h2>{t("common.assignments")}</h2>
        <span>{ordered.length || t("today.allClear")}</span>
        {openAssignments && (
          <Button variant="subtle" onClick={openAssignments}>
            {t("common.allAssignments")} ›
          </Button>
        )}
      </header>
      {tasksLoading ? (
        <Skeleton count={3} />
      ) : ordered.length === 0 ? (
        <EmptyState size="sm" description={t("today.nothingDueThisWeek")} />
      ) : (
        <div className={tasksReveal}>
          {days.map(({ day, missed, items }) => (
            <div className={styles.workDay} key={`${day}:${items[0].id}`}>
              <div className={clsx(styles.workDate, missed && styles.missed)}>
                <b>
                  {day
                    ? `${Number(day.slice(5, 7))}/${Number(day.slice(8))}`
                    : "—"}
                </b>
                {day && (
                  <small>
                    {formatJst(day, data.settings.locale, { weekday: "short" })}
                  </small>
                )}
              </div>
              <div>{items.map(row)}</div>
            </div>
          ))}
          {ordered.length > SHOWN && (
            <MoreToggle
              open={expanded}
              count={ordered.length - SHOWN}
              onToggle={() => setExpanded((value) => !value)}
            />
          )}
        </div>
      )}
    </section>
  );
}
