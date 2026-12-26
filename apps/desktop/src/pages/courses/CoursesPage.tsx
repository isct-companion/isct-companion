import { primaryModifierName } from "../../lib/shortcuts";
import { nativeOs } from "../../platform/desktop-bridge";
import { TitleRow } from "../../components/TitleRow";
import {
  ResizableWorkspace,
  WorkspaceSidebarToggle,
} from "../../components/ResizableWorkspace";
import { usePanelRef } from "react-resizable-panels";
import { t } from "../../i18n";
import { useLayoutEffect, useState, type ReactNode } from "react";
import { PlannerSides, useSideKeys } from "./sides";
import { Badge, Button, Paper, Tag, Tooltip } from "../../components/ui";
import {
  CalendarPlus,
  ClipboardCheck,
  ListChecks,
  RefreshCw,
} from "lucide-react";
import {
  useLocalStorage,
  useDebounceCallback,
  useEventCallback,
} from "usehooks-ts";

import {
  WeekTimetable,
  type Block,
  type BlockAction,
} from "../../components/timetable/timetable";

import type { PersonalEvent, TermId, Workspace } from "../../lib/model";
import type { YearPlan } from "../../generated/persistence";
import type { EventSlot } from "../../store/course-editors";

import { useCourseNote } from "../../components/timetable/CourseNoteEditor";
import { planningColumns } from "../../components/timetable/workspace";
import { tokyoDate } from "../../lib/civil-date";
import { cx, UiButton } from "../../components/ui";
import { YearQuarterPicker } from "./YearQuarterPicker";
import { BarButton, BarLabel } from "./TimetableBar";
import { TimetableExportButton } from "./TimetableExportButton";
import { SyncRing, progressLabel } from "../../components/PullRing";
import type { PageProgress } from "../../platform/sync";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import {
  useScheduleQueries,
  type PlanningWeek,
  type WorkspaceOverview,
} from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import { confirmAction } from "../../components/confirm";
import { withRecords } from "../../platform/records";
import { termLabel } from "../../lib/academic";

/** How long a quarter stays on screen before it is saved as the selected one. */
const QUARTER_SAVE_DELAY = 700;

/**
 * Timetable on the left, syllabus search on the right. Clicking a course opens
 * its details over the search (`panel`); removing happens there, so a stray
 * click on the timetable never deletes anything.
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
  addRequired,
  courseActions,
  history,
  openClashes,
  side,
  panel,
  leftPanel,
  onSlot,
  activeSlots,
  onIntensive,
  intensiveActive,
  refreshSchedule,
  pullProgress = null,
  register,
  academic,
  copyEvents,
  trials,
  notice,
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
  /** Opens the department's required courses to add. */
  addRequired: () => void;
  /** Undo and Redo over the plan's edits, shown while it can be edited. */
  history?: ReactNode;
  /** A course's own right-click entries, after its note's. */
  courseActions?: (block: Block) => BlockAction[];
  /** Shows the year's clashes over the search panel. */
  openClashes: () => void;
  /** The syllabus search panel. */
  side?: ReactNode;
  /** Course details covering the search panel while open. */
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
  /** Opens 教務Web registration with this quarter's planned courses queued. */
  register?: (term: TermId) => void;
  /** GPA / credits summary opened from the top toolbar. */
  academic?: ReactNode;
  /** The year's trial drafts by course id, as Core checks them: each block
   * of one is tagged, and marked when it needs changing. */
  trials?: YearPlan["trials"];
  /** A notice under the toolbar, about the plan as a whole. */
  notice?: ReactNode;
}) {
  // The quarter shows at once from its cached view; saving it as the
  // selected quarter waits until the person stays on one. The save is a
  // settings commit, which every view and the search read again, so saving
  // each quarter passed through would redo that work on every click.
  const commitTerm = useDebounceCallback(
    useEventCallback((termId: TermId) => {
      void mutate({ kind: "selectTerm", termId }).catch(() => undefined);
    }),
    QUARTER_SAVE_DELAY,
  );
  useLayoutEffect(
    () => () => {
      commitTerm.flush();
    },
    [commitTerm],
  );
  const selectTerm = (termId: TermId) => {
    onSelectTerm(termId);
    commitTerm(termId);
  };
  // The search panel folds away to give a narrow window's width to the
  // grid. Whatever opens something in it (a course, the clashes, a slot's
  // search) unfolds it first.
  const finderPanel = usePanelRef();
  const [finderFolded, setFinderFolded] = useState(false);
  const unfolding =
    <A extends unknown[]>(action: (...args: A) => void) =>
    (...args: A) => {
      if (finderPanel.current?.isCollapsed()) finderPanel.current.expand();
      action(...args);
    };
  const canEdit = !readOnly;
  const intensiveLabel = (
    <BarLabel
      short={t("timetable.intensiveUnscheduledShort")}
      text={t("timetable.intensiveUnscheduled")}
    />
  );
  const { noteActions, noteEditor } = useCourseNote();
  const terms = overview?.allTerms ?? [currentTerm];
  const planningQuery = useScheduleQueries<[PlanningWeek]>(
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
  const [weekLength, setWeekLength] = useLocalStorage<"5" | "7">(
    "isct-companion-courses-week-length",
    "5",
  );
  // The quarter running now marks today's weekday, which shows the now line.
  const now = useClock();
  const allColumns = planningColumns(
    planning,
    term === currentTerm ? tokyoDate(new Date(now)) : undefined,
  ).map((day) => ({
    ...day,
    blocks: day.blocks.map((block) => {
      const trial =
        block.kind === "course" && trials?.[block.courseId ?? block.id];
      return trial ? { ...block, trial } : block;
    }),
  }));
  // Five days still show a weekend day the quarter meets on (Core's
  // `weekLength`).
  const columns =
    weekLength === "7"
      ? allColumns
      : allColumns.slice(0, planning?.weekLength ?? 5);
  const removable =
    !courseCount &&
    !events.length &&
    overview.term === term &&
    overview.ownTerm;
  // The arrow keys move across the timetable side and the search side.
  const sides = useSideKeys(finderPanel);
  const openCourse = unfolding(open);
  const select = (block: Block) => {
    if (block.kind === "course") openCourse(block.id);
    else {
      const event = data.events.find((e) => e.id === block.id);
      if (event) openEvent(event, event.termId);
    }
  };
  return (
    <div className="page unifiedSchedule">
      <TitleRow nav>
        <h1 title={t("courses.planCoursesForThisQuarter")}>
          {t("common.timetable")}
        </h1>
      </TitleRow>
      {/* The page's tools: the quarter shown with its credits and what to
          look at, then refreshing and exporting it and what to add to it.
          The title row only names it. */}
      <div className="timetableBar">
        <div className="timetableBarRow">
          <YearQuarterPicker
            terms={terms}
            selected={term}
            current={currentTerm}
            onSelect={selectTerm}
            onAdd={canEdit ? addTerm : undefined}
          />
          <div className="timetableBarEnd">
            {conflictCount > 0 && (
              <Tag
                component="button"
                tone="danger"
                className="conflictBadge"
                title={t("courses.clashGroups.open")}
                onClick={unfolding(openClashes)}
              >
                {t("courses.conflictsCount", { count: conflictCount })}
              </Tag>
            )}
            {academic}
          </div>
        </div>
        <div className="timetableBarEnd">
          {refreshSchedule && (
            <Tooltip label={t("courses.refreshTimetable")}>
              <Button
                size="xs"
                variant="default"
                className="foldEarly"
                disabled={pullProgress !== null}
                aria-label={t("courses.refreshTimetable")}
                leftSection={
                  pullProgress !== null ? (
                    <SyncRing progress={pullProgress} />
                  ) : undefined
                }
                onClick={refreshSchedule}
              >
                {pullProgress !== null ? (
                  <span className="barFull">{progressLabel(pullProgress)}</span>
                ) : (
                  <BarLabel
                    icon={RefreshCw}
                    text={t("courses.refreshTimetable")}
                  />
                )}
              </Button>
            </Tooltip>
          )}
          {canEdit && history}
          {canEdit && (
            <BarButton
              icon={ListChecks}
              label={t("courses.required.open")}
              fold="foldLate"
              onClick={addRequired}
            />
          )}
          {register && canEdit && (
            <BarButton
              icon={ClipboardCheck}
              label={t("courses.register")}
              hint={t("courses.openWebRegistrationWithThis")}
              fold="foldLate"
              onClick={() => register(term)}
            />
          )}
          {readOnly && (
            <Badge
              variant="light"
              color="gray"
              title={t("courses.editingIsAvailableInThe")}
            >
              {t("courses.readOnly")}
            </Badge>
          )}
          <TimetableExportButton
            term={term}
            available={overview.term === term && overview.range !== null}
          />
          {removable && canEdit && (
            <UiButton
              className="button danger"
              onClick={async () => {
                const confirmed = await confirmAction(
                  t("courses.removeEmptyQuarterConfirm", {
                    term: termLabel(term),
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
            </UiButton>
          )}
          {canEdit && copyEvents && planning?.carryOver && (
            <Button
              size="xs"
              variant="subtle"
              onClick={() =>
                void copyEvents(planning.carryOver!.termId as TermId, term)
              }
            >
              {t("courses.copyCountWeeklyEventsFrom", {
                count: planning.carryOver.count,
                term: termLabel(planning.carryOver.termId),
              })}
            </Button>
          )}
          {canEdit && (
            <BarButton
              icon={CalendarPlus}
              label={t("courses.weeklyEvent")}
              fold="foldEarly"
              onClick={() => openEvent(undefined, term)}
            />
          )}
          <WorkspaceSidebarToggle
            panel={finderPanel}
            collapsed={finderFolded}
            controls="planner-finder"
            side="second"
            label={t("courses.toggleFinder")}
          />
        </div>
      </div>
      {notice}
      <div className="coursesBody" data-sidebar-collapsed={finderFolded}>
        <ResizableWorkspace
          id="planner"
          enabled
          secondSize={320}
          firstMin="50%"
          secondMin={240}
          secondMax="50%"
          collapsible="second"
          panelRef={finderPanel}
          onCollapse={setFinderFolded}
        >
          <div className="coursesLeft" {...sides.left}>
            <Paper component="section" className="ttCard">
              {
                <div className="intensiveLane">
                  {canEdit && onIntensive ? (
                    <UiButton
                      type="button"
                      className={cx(
                        "intensiveToggle foldLate",
                        intensiveActive && "active",
                      )}
                      aria-pressed={Boolean(intensiveActive)}
                      title={`${t("courses.findIntensiveCourses")} · ${t(
                        "timetable.slotAppendHint",
                        { modifier: primaryModifierName(nativeOs()) },
                      )}`}
                      onClick={unfolding((event: React.MouseEvent) =>
                        onIntensive(event.metaKey || event.ctrlKey),
                      )}
                    >
                      {intensiveLabel}
                    </UiButton>
                  ) : (
                    <b className="foldLate">{intensiveLabel}</b>
                  )}
                  <div>
                    {unscheduled.map((course) => (
                      <Tooltip key={course.id} label={course.title}>
                        <UiButton
                          type="button"
                          style={
                            { "--course": course.color } as React.CSSProperties
                          }
                          onClick={() => openCourse(course.id)}
                        >
                          <span>{course.title}</span>
                        </UiButton>
                      </Tooltip>
                    ))}
                    {!unscheduled.length && <small>{t("courses.none")}</small>}
                  </div>
                  <UiButton
                    type="button"
                    className="weekLength"
                    aria-pressed={weekLength === "7"}
                    title={t("courses.showTheWeekend")}
                    onClick={() =>
                      setWeekLength(weekLength === "7" ? "5" : "7")
                    }
                  >
                    {weekLength === "7"
                      ? t("courses.sevenDays")
                      : t("courses.fiveDays")}
                  </UiButton>
                </div>
              }
              <WeekTimetable
                days={columns}
                axis={planning?.axis}
                onSelect={select}
                now={now}
                onSlot={canEdit && onSlot ? unfolding(onSlot) : undefined}
                onAddEvent={
                  canEdit
                    ? (day, periods) =>
                        openEvent(undefined, term, { day, periods })
                    : undefined
                }
                activeSlots={activeSlots}
                actionsFor={
                  canEdit
                    ? (block) => [
                        ...noteActions(block),
                        ...(courseActions?.(block) ?? []),
                      ]
                    : undefined
                }
              />
            </Paper>
            {leftPanel && (
              <div className="coursesSidePanel" tabIndex={-1}>
                {leftPanel}
              </div>
            )}
          </div>
          <div
            className="coursesSide"
            id="planner-finder"
            inert={finderFolded}
            {...sides.right}
          >
            <div className="coursesInspector">
              <PlannerSides value={sides.context}>{side}</PlannerSides>
              {panel && (
                <div className="coursesSidePanel" tabIndex={-1}>
                  {panel}
                </div>
              )}
            </div>
          </div>
        </ResizableWorkspace>
      </div>
      {noteEditor}
    </div>
  );
}

/** Courses with the records it shows (`platform/records`). */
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
