import { EyeOff } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { DueChip } from "../../features/assignments/DueChip";
import {
  assignmentRowStatus,
  attentionOrder,
  submissionLabel,
} from "../../lib/academic";
import { t } from "../../i18n";
import {
  Box,
  Button,
  EmptyState,
  Group,
  NavLink,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import clsx from "clsx";
import { ContextMenu, MoreToggle, Skeleton } from "../../components/ui";
import { type Assignment, type Workspace } from "../../lib/model";
import { formatJst, jstClock, tokyoDate } from "../../lib/civil-date";
import { type TaskView } from "../../api/core-query";
import { CourseMark } from "../../features/courses/CourseRow";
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
  openTask,
  hideAssignment,
  openAssignments,
}: {
  data: Workspace;
  taskView?: TaskView;
  tasksLoading: boolean;
  tasksReveal?: string;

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
    const { submitted } = assignmentRowStatus(state, due);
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
        <NavLink
          component="button"
          type="button"
          className={styles.workRow}
          style={{ "--course": course?.color } as CSSProperties}
          leftSection={<CourseMark />}
          label={assignment.title}
          description={[course?.title ?? "LMS", status]
            .filter(Boolean)
            .join(" · ")}
          rightSection={
            due && (
              <Stack gap={0} align="flex-end">
                <DueChip
                  due={due}
                  submitted={submitted}
                  brief
                  locale={data.settings.locale}
                />
                {/* A deadline at 0:00 ends the night before its date. */}
                <Text component="time" size="xs" c="muted">
                  {jstClock(new Date(due.at))}
                </Text>
              </Stack>
            )
          }
          onClick={() => openTask(assignment.id)}
        />
      </ContextMenu>
    );
  };
  return (
    <Box
      component="section"
      pt="space10"
      pb="space4"
      data-today-section="assignments"
    >
      <Group component="header" gap="space3" mb="space2">
        <Title order={2} size="h3">
          {t("common.assignments")}
        </Title>
        <Text component="span" size="xs" c="muted" me="auto">
          {ordered.length || t("today.allClear")}
        </Text>
        {openAssignments && (
          <Button variant="subtle" onClick={openAssignments}>
            {t("common.allAssignments")} ›
          </Button>
        )}
      </Group>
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
    </Box>
  );
}
