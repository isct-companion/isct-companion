import { useEntrance } from "../../components/use-entrance";
import { dayShort } from "../../components/timetable/timetable";
import { TitleRow, TitlebarNav } from "../../components/TitleRow";
import { BookOpen, ListChecks } from "lucide-react";
import { DueChip } from "../../components/DueChip";
import {
  EmptyState,
  SegmentedControl,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import { SearchInput, Skeleton } from "../../components/ui";
import styles from "./lectures.module.scss";
import {
  ResizableWorkspace,
  WorkspaceSidebarToggle,
} from "../../components/ResizableWorkspace";
import { KeptPage } from "../../app/KeptPage";
import { usePanelRef } from "react-resizable-panels";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { TermId, Workspace } from "../../lib/model";
import {
  addCivilDays as addDays,
  civilWeekday,
  tokyoDate,
} from "../../lib/civil-date";
import { QuarterSelect } from "../../components/courses/QuarterSelect";
import { t } from "../../i18n";
import type { CourseEntry } from "../../features/lms";
import { useClock } from "../../platform/use-clock";
import {
  useScheduleQueries,
  useScheduleQuery,
} from "../../platform/core-query";
import { withRecords } from "../../platform/records";
import { LectureAssignments } from "./LectureAssignments";
import type { LectureMeeting } from "../../generated/persistence";
import courseRows from "../../components/courses/course-rows.module.scss";
import clsx from "clsx";
import shell from "../../app/shell.module.scss";

function meetingLabel(
  meeting: LectureMeeting,
  today: string,
  tomorrow: string,
) {
  if (meeting.inClass) return t("common.now");
  const day =
    meeting.date === today
      ? "common.today"
      : meeting.date === tomorrow
        ? "common.tomorrow"
        : dayShort[civilWeekday(meeting.date) - 1];
  return `${t(day)} ${meeting.startTime.replace(/^0/, "")}`;
}

function LectureDeskBody({
  data,
  term,
  entry,
  select,
  active,
  renderWorkspace,
  restoreAssignment,
  assignmentsRequest,
  railHovered = false,
}: {
  railHovered?: boolean;
  data: Workspace;
  term: TermId;
  entry: CourseEntry | null;
  select: (
    courseId: string,
    assignmentId?: string,
    term?: TermId | null,
  ) => void;
  active: boolean;
  renderWorkspace: (
    entry: CourseEntry,
    active: boolean,
    sidebarToggle?: ReactNode,
  ) => ReactNode;
  /** Brings a hidden assignment back to Today and this list. */
  restoreAssignment?: (assignmentId: string) => void;
  /** Changes when Today asks for the full assignment archive. */
  assignmentsRequest?: number;
}) {
  const sidebar = usePanelRef();
  const [collapsed, setCollapsed] = useState(false);
  const [floating, setFloating] = useState(false);
  const [listHovered, setListHovered] = useState(false);
  const [listFocused, setListFocused] = useState(false);
  useEffect(() => {
    if (!active || !collapsed) {
      setFloating(false);
      return;
    }
    if (railHovered || listHovered || listFocused) {
      setFloating(true);
      return;
    }
    // Bridge the gap between the rail and the floating list.
    const timer = window.setTimeout(() => setFloating(false), 200);
    return () => window.clearTimeout(timer);
  }, [active, collapsed, railHovered, listHovered, listFocused]);
  const choose = (courseId: string, assignmentId?: string) => {
    setFloating(false);
    setQuery("");
    chosenHere.current = true;
    select(courseId, assignmentId, allAssignments ? null : shownTerm);
  };

  // The quarter shown here is browsed on its own; it starts at the current one.
  const [shownTerm, setShownTerm] = useState(term);
  const lastTerm = useRef(term);
  useEffect(() => {
    if (lastTerm.current !== term) {
      lastTerm.current = term;
      setShownTerm(term);
    }
  }, [term]);
  const [query, setQuery] = useState("");
  // The list shows the quarter's lectures, or all of its assignments.
  const [mode, setMode] = useState<"lectures" | "assignments">("lectures");
  const [allQuarters, setAllQuarters] = useState(false);
  const allAssignments = mode === "assignments" && allQuarters;
  // Only a new request switches; a quarter change keeps the chosen mode.
  useEntrance(assignmentsRequest || undefined, () => {
    setMode("assignments");
    setAllQuarters(true);
    setQuery("");
    setShownTerm(term);
  });
  // A course chosen from this list enters its pane; one opened from another
  // page arrives with that page's transition instead.
  const chosenHere = useRef(false);
  const takeChoice = () => {
    const here = chosenHere.current;
    chosenHere.current = false;
    return here;
  };
  const [entering, setEntering] = useState<string | null>(null);
  const endEntrance = (event: React.AnimationEvent) => {
    if (event.target === event.currentTarget) setEntering(null);
  };
  // Only a new navigation selects its quarter, and its mode unless it was
  // chosen here: the work due on a lecture opens without leaving the list.
  useEntrance(entry?.request, () => {
    if (!entry) return;
    if (takeChoice()) setEntering(entry.courseId);
    else setMode(entry.assignmentId ? "assignments" : "lectures");
    setAllQuarters(entry.term === null);
    setQuery("");
    const course = data.courses.find((course) => course.id === entry.courseId);
    const target = entry.term ?? course?.termId;
    if (entry.term !== null && target) setShownTerm(target as TermId);
  });
  const nowIso = useClock(active);
  const today = tokyoDate(new Date(nowIso));
  const tomorrow = addDays(today, 1);
  const snapshotQuery = useScheduleQueries([
    { kind: "lectureList", term: shownTerm, now: nowIso },
    { kind: "taskView", now: nowIso },
  ]);
  const snapshot = snapshotQuery.value;
  // Nothing read yet: the list draws placeholders, not "no lectures".
  const listLoading = snapshotQuery.pending && !snapshot;
  const schedule = snapshot?.[0];
  const search = useScheduleQuery(
    { kind: "lectureSearch", term: allAssignments ? null : shownTerm, query },
    Boolean(query.trim()),
  ).value;
  const taskView = snapshot?.[1];
  const terms = schedule?.allTerms.length ? schedule.allTerms : [term];
  const courses = schedule?.courses ?? [];

  // Whether the assignment list has anything to pick, in this quarter or,
  // across quarters, in the whole record.
  const assignmentGroups = allAssignments
    ? taskView?.record
    : taskView?.byTerm[shownTerm];
  const hasAssignments = Boolean(
    assignmentGroups &&
    Object.entries(assignmentGroups).some(
      ([group, ids]) => group !== "hiddenIds" && ids.length > 0,
    ),
  );
  const needle = query.trim().toLowerCase();
  const shown = needle
    ? courses.filter((course) => search?.courseIds.includes(course.id))
    : courses;

  // The two most recent lectures stay mounted so switching back is instant.
  const [recent, setRecent] = useState<CourseEntry[]>([]);
  useEffect(() => {
    if (entry)
      setRecent((previous) =>
        [
          ...previous.filter((item) => item.courseId !== entry.courseId),
          entry,
        ].slice(-2),
      );
  }, [entry]);
  const retained = entry
    ? [
        ...recent.filter((item) => item.courseId !== entry.courseId),
        entry,
      ].slice(-2)
    : recent;

  const sidebarToggle = (
    <WorkspaceSidebarToggle
      panel={sidebar}
      collapsed={collapsed}
      controls="lecture-sidebar"
      onToggle={() => {
        setFloating(false);
        setListFocused(false);
        setListHovered(false);
      }}
    />
  );
  // With the list folded away the content column is first after the rail,
  // so its title row starts with Back, Forward and the sidebar button.
  const contentStart = collapsed ? (
    <TitlebarNav sidebar={sidebarToggle} />
  ) : undefined;

  return (
    <div
      className={clsx(shell.page, styles.lectureDesk)}
      data-sidebar-collapsed={collapsed}
      data-sidebar-floating={collapsed && floating}
      onKeyDown={(event) => {
        if (event.key === "Escape" && floating) {
          setFloating(false);
          setListFocused(false);
        }
      }}
    >
      <ResizableWorkspace
        id="lectures"
        enabled
        firstSize={220}
        firstCollapsible
        firstPanelRef={sidebar}
        onFirstCollapse={setCollapsed}
        firstMin={210}
        firstMax="45%"
        secondMin="45%"
      >
        <nav
          id="lecture-sidebar"
          className={styles.lectureList}
          aria-label={t("common.lectures")}
          inert={collapsed && !floating}
          onPointerEnter={() => setListHovered(true)}
          onPointerLeave={() => setListHovered(false)}
          onFocusCapture={() => setListFocused(true)}
          onBlurCapture={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget))
              setListFocused(false);
          }}
        >
          {/* Folded, the content's title row carries these buttons. */}
          {!collapsed && (
            <TitleRow
              nav
              sidebar={sidebarToggle}
              className={styles.lectureListHeader}
            >
              <h1>{t("common.lectures")}</h1>
            </TitleRow>
          )}
          <QuarterSelect
            value={allAssignments ? "all" : shownTerm}
            terms={terms}
            all={mode === "assignments"}
            onChange={(value) => {
              setQuery("");
              setAllQuarters(value === "all");
              if (value !== "all") setShownTerm(value as TermId);
            }}
          />
          <div
            className={styles.lectureModeGroup}
            role="group"
            aria-label={t("lectures.show")}
          >
            <SegmentedControl
              className={styles.lectureMode}
              size="xs"
              value={mode}
              onChange={(item) => {
                setMode(item as typeof mode);
                setQuery("");
              }}
              data={[
                { value: "lectures", label: t("common.lectures") },
                { value: "assignments", label: t("common.assignments") },
              ]}
            />
          </div>
          <SearchInput
            className={courseRows.lectureFilter}
            aria-label={t("common.filter")}
            placeholder={t("lectures.filter")}
            value={query}
            onChange={setQuery}
          />
          {mode === "assignments" && (
            <LectureAssignments
              data={data}
              taskView={taskView}
              shownTerm={allAssignments ? undefined : shownTerm}
              search={search}
              needle={needle}
              entry={entry}
              choose={choose}
              restoreAssignment={restoreAssignment}
            />
          )}
          {mode === "lectures" && listLoading && <Skeleton count={5} />}
          {mode === "lectures" &&
            !listLoading &&
            shown.map((lecture) => {
              const meeting = schedule?.nextByCourse[lecture.id];
              const workId = taskView?.nearestByCourse[lecture.id];
              const due = workId ? taskView?.deadlines[workId] : undefined;
              return (
                <div
                  key={lecture.id}
                  className={clsx(
                    courseRows.lectureRow,
                    entry?.courseId === lecture.id && courseRows.selected,
                    meeting?.inClass && courseRows.now,
                  )}
                  style={{ "--course": lecture.color } as React.CSSProperties}
                >
                  <UnstyledButton
                    className={courseRows.lectureRowMain}
                    aria-current={
                      entry?.courseId === lecture.id ? "true" : undefined
                    }
                    onClick={() => choose(lecture.id)}
                  >
                    <b>{lecture.title}</b>
                    <small>
                      {[
                        lecture.code,
                        meeting && meetingLabel(meeting, today, tomorrow),
                        meeting?.room,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </small>
                  </UnstyledButton>
                  {due && workId && (
                    <Tooltip
                      label={
                        data.assignments.find((item) => item.id === workId)
                          ?.title ?? t("common.assignments")
                      }
                    >
                      <UnstyledButton
                        className={styles.lectureRowDue}
                        onClick={() => choose(lecture.id, workId)}
                      >
                        <DueChip due={due} locale={data.settings.locale} />
                      </UnstyledButton>
                    </Tooltip>
                  )}
                </div>
              );
            })}
          {mode === "lectures" && !listLoading && !shown.length && (
            <EmptyState
              size="sm"
              icon={<BookOpen />}
              description={t(
                courses.length
                  ? "lectures.noMatchingLectures"
                  : "lectures.noLecturesOnThisQuarters",
              )}
            />
          )}
        </nav>
        <div className={styles.lectureContent}>
          <div className={styles.lectureCourseContent}>
            {!entry && <TitleRow>{contentStart}</TitleRow>}
            {/* The list says when there is nothing to choose. */}
            {!entry && mode === "lectures" && shown.length > 0 && (
              <EmptyState
                icon={<BookOpen />}
                description={t("common.chooseACourse")}
              />
            )}
            {!entry && mode === "assignments" && hasAssignments && (
              <EmptyState
                icon={<ListChecks />}
                description={t("lectures.chooseAnAssignment")}
              />
            )}
            {retained.map((item) => (
              <div
                className={clsx(
                  styles.lectureSlot,
                  entering === item.courseId && styles.entering,
                )}
                key={item.courseId}
                hidden={entry?.courseId !== item.courseId}
                onAnimationEnd={endEntrance}
              >
                {/* Its own overlay layer, so a course's popovers hide with it
                    when another course takes the pane. */}
                <KeptPage visible={active && entry?.courseId === item.courseId}>
                  {renderWorkspace(
                    item,
                    active && entry?.courseId === item.courseId,
                    entry?.courseId === item.courseId
                      ? contentStart
                      : undefined,
                  )}
                </KeptPage>
              </div>
            ))}
          </div>
        </div>
      </ResizableWorkspace>
    </div>
  );
}

/** LectureDesk with the records it shows (`platform/records`). */
export const LectureDesk = withRecords(
  [
    "assignments",
    "courses",
    "materials",
    "memberships",
    "planItems",
    "academicProfile",
    "lmsCourses",
  ],
  LectureDeskBody,
);
