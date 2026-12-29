import { primaryModifierName } from "../../platform/shortcuts";
import { nativeOs } from "../../api/desktop-bridge";
import { TitleRow } from "../../components/TitleRow";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { t } from "../../i18n";
import { useRef, type ReactNode } from "react";
import { Badge, Button, Flex, Group, Stack, Text } from "@mantine/core";
import { IconButton } from "../../components/ui";
import { useDebouncedCallback, useLocalStorage } from "@mantine/hooks";

import { WeekTimetable, type Block } from "../../features/timetable/timetable";

import type { PersonalEvent, TermId, Workspace } from "../../lib/model";
import type { EventSlot } from "../../stores/course-editors";

import { CourseMark } from "../../features/courses/CourseRow";
import { planningColumns } from "../../features/timetable/workspace";
import { tokyoDate } from "../../lib/civil-date";
import { YearQuarterPicker } from "./YearQuarterPicker";
import { RefreshCw } from "lucide-react";
import { TimetableMenu } from "./TimetableMenu";
import { SyncRing, progressLabel } from "../../components/PullRing";
import type { PageProgress } from "../../api/sync";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import {
  useScheduleQueries,
  type PlanningWeek,
  type WorkspaceOverview,
} from "../../api/core-query";
import { useClock } from "../../hooks/use-clock";
import { confirmAction } from "../../components/confirm";
import { withRecords } from "../../api/records";
import styles from "./courses.module.scss";
import timetableStyles from "../../features/timetable/timetable.module.scss";

/**
 * Timetable on the left; on the right the quarter's courses, or a syllabus
 * search. Clicking a course opens its details over that side (`panel`);
 * removing happens there, so a stray click on the timetable never deletes
 * anything.
 */
function CoursesBody({
  data,
  currentTerm,
  term,
  overview,
  cachedPlanning,
  onSelectTerm,
  readOnly,
  mutate,
  open,
  openEvent,
  addTerm,
  side,
  panel,
  leftPanel,
  onSlot,
  activeSlots,
  onIntensive,
  intensiveActive,
  refreshSchedule,
  pullProgress = null,
  copyEvents,
}: {
  data: Workspace;
  currentTerm: TermId;
  term: TermId;
  overview: WorkspaceOverview;
  cachedPlanning?: PlanningWeek;
  onSelectTerm: (term: TermId) => void;
  readOnly: boolean;
  mutate: (intent: WorkspaceIntent) => Promise<unknown>;
  /** Shows a course's details over the search panel. */
  open: (courseId: string) => void;
  openEvent: (
    event: PersonalEvent | undefined,
    term: TermId,
    slot?: EventSlot,
  ) => void;
  /** Copies an earlier quarter's weekly events into this one; absent when read-only. */
  copyEvents?: (from: TermId, term: TermId) => Promise<unknown>;
  addTerm: () => void;
  /** The quarter's courses and the syllabus search. */
  side?: ReactNode;
  /** Course details covering that side while open. */
  panel?: ReactNode;
  /** A search result's details covering the timetable while open. */
  leftPanel?: ReactNode;
  /** A free slot was clicked; `append` when ⌘ (macOS) or Ctrl was held. */
  onSlot?: (day: number, from: number, to: number, append: boolean) => void;
  activeSlots?: ReadonlySet<string>;
  /** The 集中 lane toggles the intensive condition. */
  onIntensive?: (append: boolean) => void;
  intensiveActive?: boolean;
  /** Re-reads what the grid is drawn from: LMS quarter grids and 教務 registrations. */
  refreshSchedule?: () => void;
  /** 0–100 while an official pull runs, else null. */
  pullProgress?: PageProgress;
}) {
  const lastQuarterClick = useRef(-Infinity);
  const commitTerm = useDebouncedCallback(
    (termId: TermId) => {
      void mutate({ kind: "selectTerm", termId }).catch(() => undefined);
    },
    { delay: 100, flushOnUnmount: true },
  );
  const selectTerm = (termId: TermId) => {
    onSelectTerm(termId);
    const now = performance.now();
    const first = now - lastQuarterClick.current >= 100;
    lastQuarterClick.current = now;
    commitTerm(termId);
    // Flush the first click immediately; debounce the remaining burst.
    if (first) commitTerm.flush();
  };
  const canEdit = !readOnly;
  const terms = overview?.allTerms ?? [currentTerm];
  const planningQuery = useScheduleQueries(
    [{ kind: "planningWeek", term }],
    !cachedPlanning,
  );
  const planning =
    cachedPlanning ??
    (planningQuery.pending ? undefined : planningQuery.value?.[0]);
  // Courses of this quarter, a 3Q–4Q course in each of its quarters.
  const courseCount = overview?.termCourseIds.length ?? 0;
  const events = data.events.filter((e) => e.termId === term);
  const scheduled = planning?.courses ?? [];
  // Intensive or unpublished times have no grid cell; they get their own lane.
  const unscheduled = scheduled.filter((course) => !course.meetings.length);
  const conflictCount = planning?.conflictCount ?? 0;
  const [weekLength, setWeekLength] = useLocalStorage<"5" | "7">({
    key: "isct-companion-courses-week-length",
    defaultValue: "5",
    getInitialValueInEffect: false,
  });
  // The quarter running now marks today's weekday, which shows the now line.
  const now = useClock();
  const allColumns = planningColumns(
    planning,
    term === currentTerm ? tokyoDate(new Date(now)) : undefined,
  );
  // Five days still show a weekend day the quarter meets on (Core's
  // `weekLength`).
  const columns =
    weekLength === "7"
      ? allColumns
      : allColumns.slice(0, planning?.weekLength ?? 5);
  const removable =
    !courseCount && !events.length && (data.terms ?? []).includes(term);
  const select = (block: Block) => {
    if (block.kind === "course") open(block.id);
    else {
      const event = data.events.find((e) => e.id === block.id);
      if (event) openEvent(event, event.termId);
    }
  };
  return (
    <Stack variant="column" gap={0} data-quarter-page>
      <TitleRow nav>
        <h1 title={t("courses.planCoursesForThisQuarter")}>
          {t("common.timetable")}
        </h1>
      </TitleRow>
      {/* The quarter shown, and what is done to it now and then. What is in
          it, its credits and its registration are beside the grid. */}
      <Group variant="bar" wrap="nowrap" data-timetable-bar>
        <YearQuarterPicker
          terms={terms}
          selected={term}
          current={currentTerm}
          onSelect={selectTerm}
          onAdd={canEdit ? addTerm : undefined}
        />
        <Group gap="space3" wrap="nowrap" ml="auto" miw={0}>
          {readOnly && (
            <Badge title={t("courses.editingIsAvailableInThe")}>
              {t("courses.readOnly")}
            </Badge>
          )}
          {conflictCount > 0 && (
            <Badge
              component="button"
              color="danger"
              data-conflicts
              title={t("courses.showTheFirstConflict")}
              onClick={() => {
                const first = planning?.conflicts?.[0];
                if (first) open(first.courseId);
              }}
            >
              {t("courses.conflictsCount", { count: conflictCount })}
            </Badge>
          )}

          {removable && canEdit && (
            <Button
              variant="light"
              color="danger"
              onClick={async () => {
                const confirmed = await confirmAction(
                  t("courses.removeEmptyQuarterConfirm", {
                    term: term.replace("-", " "),
                  }),
                  t("common.remove"),
                );
                if (confirmed)
                  await mutate({ kind: "removeTerm", termId: term }).catch(
                    () => undefined,
                  );
              }}
            >
              {t("courses.removeEmptyQuarter")}
            </Button>
          )}
          {canEdit && copyEvents && planning?.carryOver && (
            <Button
              variant="subtle"
              onClick={() =>
                void copyEvents(planning.carryOver!.termId as TermId, term)
              }
            >
              {t("courses.copyCountWeeklyEventsFrom", {
                count: planning.carryOver.count,
                term: planning.carryOver.termId.replace("-", " "),
              })}
            </Button>
          )}
          <Group variant="tools">
            {refreshSchedule && (
              <IconButton
                variant="tool"
                label={
                  pullProgress !== null
                    ? progressLabel(pullProgress)
                    : t("courses.refreshTimetable")
                }
                aria-label={t("courses.refreshTimetable")}
                disabled={pullProgress !== null}
                onClick={refreshSchedule}
              >
                {pullProgress !== null ? (
                  <SyncRing progress={pullProgress} />
                ) : (
                  <RefreshCw aria-hidden />
                )}
              </IconButton>
            )}
            <TimetableMenu
              term={term}
              available={overview.term === term && overview.range !== null}
              addEvent={canEdit ? () => openEvent(undefined, term) : undefined}
            />
          </Group>
        </Group>
      </Group>
      <ResizableWorkspace
        id="planner"
        enabled
        secondSize="44%"
        firstMin="40%"
        secondMin={280}
        secondMax="55%"
      >
        <Stack gap={0} pos="relative" className={styles.coursesLeft}>
          <section className={timetableStyles.ttCard}>
            <Group variant="bar" wrap="nowrap">
              {canEdit && onIntensive ? (
                <Button
                  variant={intensiveActive ? "light" : "default"}
                  size="compact-xs"
                  aria-pressed={Boolean(intensiveActive)}
                  title={`${t("courses.findIntensiveCourses")} · ${t(
                    "timetable.slotAppendHint",
                    { modifier: primaryModifierName(nativeOs()) },
                  )}`}
                  onClick={(event) =>
                    onIntensive(event.metaKey || event.ctrlKey)
                  }
                >
                  {t("timetable.intensiveUnscheduled")}
                </Button>
              ) : (
                <Text size="sm" fw={600} c="muted" flex="none">
                  {t("timetable.intensiveUnscheduled")}
                </Text>
              )}
              <Group
                gap="space3"
                wrap="nowrap"
                miw={0}
                className={styles.intensiveCourses}
              >
                {unscheduled.map((course) => (
                  <Button
                    size="compact-sm"
                    variant="light"
                    color="ink"
                    leftSection={<CourseMark />}
                    key={course.id}
                    style={{ "--course": course.color } as React.CSSProperties}
                    onClick={() => open(course.id)}
                  >
                    {course.title}
                  </Button>
                ))}
                {!unscheduled.length && (
                  <Text size="xs" c="muted">
                    {t("courses.none")}
                  </Text>
                )}
              </Group>
              <Button
                variant="default"
                size="compact-xs"
                ms="auto"
                data-week-length
                aria-pressed={weekLength === "7"}
                title={t("courses.showTheWeekend")}
                onClick={() => setWeekLength(weekLength === "7" ? "5" : "7")}
              >
                {weekLength === "7"
                  ? t("courses.sevenDays")
                  : t("courses.fiveDays")}
              </Button>
            </Group>
            <WeekTimetable
              days={columns}
              axis={planning?.axis}
              onSelect={select}
              now={now}
              onSlot={canEdit ? onSlot : undefined}
              onAddEvent={
                canEdit
                  ? (day, periods) =>
                      openEvent(undefined, term, { day, periods })
                  : undefined
              }
              activeSlots={activeSlots}
            />
          </section>
          {leftPanel && (
            <Flex pos="absolute" inset={0} className={styles.coursesSidePanel}>
              {leftPanel}
            </Flex>
          )}
        </Stack>
        <Stack gap={0} pos="relative" className={styles.coursesSide}>
          {side}
          {panel && (
            <Flex pos="absolute" inset={0} className={styles.coursesSidePanel}>
              {panel}
            </Flex>
          )}
        </Stack>
      </ResizableWorkspace>
    </Stack>
  );
}

/** Courses with the records it shows (`api/records`). */
export const Courses = withRecords(
  [
    "assignments",
    "courses",
    "events",
    "memberships",
    "planItems",
    "intensiveSchedules",
    "exceptions",
    "academicProfile",
  ],
  CoursesBody,
);
