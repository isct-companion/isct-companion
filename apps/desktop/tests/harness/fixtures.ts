import timetableAxis from "./timetable-axis.json";
import { addCivilDays, tokyoDate } from "@app/lib/civil-date";
import { seedWorkspace } from "@app/lib/model";
import type { Course, PlanItem, Workspace } from "@app/lib/model";
import type {
  AssignmentGroups,
  TaskView,
  FinderCourse,
  TimetableAxis,
  WorkspaceChange,
  SchoolSessionSnapshot,
  SchoolSessionState,
} from "@app/generated/persistence";
import type { QueryTable } from "./core";

/**
 * Data builders shared by the suites.
 *
 * The academic year is pinned to 2026 because the school's published quarter
 * dates, the drift-checked syllabus fixtures and the live site all agree on it.
 */
export const YEAR = 2026;
export const TERM = "2026-3Q" as const;
export const TERM_RANGE = { from: "2026-09-28", to: "2026-12-02" };
export const SYLLABUS_SCOPE = "4/0-904-342300-0-0";
export const DEVICE = "device:test";
export const UPDATED_AT = "2026-10-01T00:00:00.000Z";

export function emptyTaskView(): TaskView {
  const groups = (): AssignmentGroups => ({
    pinnedIds: [],
    dueTodayIds: [],
    dueTomorrowIds: [],
    dueThisWeekIds: [],
    dueNextWeekIds: [],
    laterIds: [],
    undatedIds: [],
    pastRecentIds: [],
    pastEarlierIds: [],
    hiddenIds: [],
  });
  return {
    today: groups(),
    record: groups(),
    byTerm: {},
    pendingIds: [],
    deadlines: {},
    states: {},
    nearestByCourse: {},
    handInAvailability: {},
  };
}

/** Both accounts' sessions in a snapshot, with no sign-in problem, retry
 * time or maintenance recorded. */
export function schoolProfiles(
  science: SchoolSessionState,
  tokyoTech: SchoolSessionState,
): SchoolSessionSnapshot["profiles"] {
  const session = (state: SchoolSessionState) => ({
    signOutPending: false,
    refusalUnsaved: false,
    state,
    presentation: {
      stateKey: {
        "not-configured": "common.notConnected",
        normal: "schoolSession.state.normal",
        "signing-in": "common.signingIn",
        refused: "schoolSession.state.refused",
        "needs-web": "schoolSession.state.needsWeb",
        unavailable: "schoolSession.state.unavailable",
      }[state],
      reasonKey: null,
      recovery: [],
      time: null,
      retryWaits: false,
    },
    problem: null,
    maintenance: null,
  });
  return { science: session(science), tokyoTech: session(tokyoTech) };
}

/** A syllabus offering as the finder and catalog return it. */
export function offering(
  id: string,
  code: string,
  title: string,
  overrides: Partial<FinderCourse> = {},
): FinderCourse {
  return {
    id,
    year: YEAR,
    quarters: ["3Q"],
    code,
    title,
    instructors: ["Teacher"],
    instructionLanguage: "ja",
    format: { kinds: ["lecture"] },
    credits: { lecture: 2, exercise: 0, lab: 0 },
    schedule: [{ kind: "weekly", day: 2, periods: [7, 8] }],
    syllabusUrl: `https://syllabus.s.isct.ac.jp/courses/${YEAR}/${SYLLABUS_SCOPE}/${id}`,
    ...overrides,
  };
}

/** The workspace row the shell renders for a placed offering. */
export function courseFor(
  source: FinderCourse,
  overrides: Partial<Course> = {},
): Course {
  const title = source.title || source.code;
  return {
    id: `${YEAR}-${source.id}`,
    kind: "course",
    rev: 1,
    updatedAt: UPDATED_AT,
    updatedBy: DEVICE,
    termId: TERM,
    offeringId: source.id,
    names: {
      title: { en: source.title },
      instructor: { en: source.instructors?.[0] },
    },
    code: source.code,
    title,
    instructor: "Teacher",
    credits: 2,
    creditSplit: source.credits,
    instructionLanguage: "ja",
    color: "#556b8d",
    meetings: [
      {
        days: [2],
        periods: [7, 8],
        startTime: "15:25",
        endTime: "17:05",
        room: "",
      },
    ],
    url: source.syllabusUrl,
    source: { provider: "kyomu", externalId: source.id },
    ...overrides,
  } as Course;
}

export function planItemFor(
  course: Course,
  overrides: Partial<PlanItem> = {},
): PlanItem {
  return {
    id: "018f0000-0000-7000-8000-000000000002",
    kind: "plan-item",
    rev: 1,
    updatedAt: UPDATED_AT,
    updatedBy: DEVICE,
    termId: TERM,
    courseId: course.id,
    offeringId: course.offeringId,
    state: "planned",
    ...overrides,
  } as PlanItem;
}

/** A workspace with the term, device and any extra rows pinned for a suite. */
export function workspaceFixture(
  rows: { courses?: Course[]; planItems?: PlanItem[] } = {},
): Workspace {
  const workspace = seedWorkspace();
  workspace.deviceId = DEVICE;
  workspace.selectedTerm = TERM;
  workspace.currentTerm = TERM;
  workspace.terms = [TERM];
  // Suites test their own screens; the first-run notice has its own case.
  workspace.settings.dataNoticeAcknowledgedAt = UPDATED_AT;
  workspace.courses.push(...(rows.courses ?? []));
  workspace.planItems.push(...(rows.planItems ?? []));
  return workspace;
}

export function overviewFor(
  workspace: Workspace,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  const active = workspace.courses;
  const colors: Record<string, string> = {};
  for (const row of active) colors[row.id] = row.color;
  return {
    term: TERM,
    currentTerm: TERM,
    selectedTerm: TERM,
    todayTerm: TERM,
    coursesTerm: TERM,
    range: TERM_RANGE,
    courses: active,
    termCourseIds: active.map((row) => row.id),
    declaredCredits: null,
    termCredits: active.reduce((total, row) => total + row.credits, 0),
    colors,
    enrolledCourseIds: active.map((row) => row.id),
    placements: {},
    allTerms: [TERM],
    defaultFinderKeys: [],
    ...overrides,
  };
}

export function planningWeekFor(
  workspace: Workspace,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  const active = workspace.courses;
  // Blocks land on the day each meeting names, so a fixture course with a
  // Tuesday and a Friday meeting produces blocks on both.
  const blocks = active.flatMap((row) =>
    row.meetings.flatMap((meeting, slot) =>
      meeting.days.map((day) => ({
        key: `${row.id}-${slot}-${day}`,
        id: row.id,
        courseId: row.id,
        kind: "course",
        date: "",
        title: row.title,
        subtitle: row.code,
        room: meeting.room ?? "",
        roomLabel: meeting.room ?? "",
        startTime: meeting.startTime ?? "15:25",
        endTime: meeting.endTime ?? "17:05",
        color: row.color,
        mark: "class" as const,
        day,
      })),
    ),
  );
  return {
    axis: DEFAULT_TIMETABLE_AXIS,
    courses: active,
    days: Array.from({ length: 7 }, (_, index) => ({
      day: index + 1,
      blocks: blocks
        .filter((block) => block.day === index + 1)
        .map(({ day: _day, ...block }) => block),
    })),
    // Core's `week_length`: Friday, or the last weekend day a meeting falls on.
    weekLength: Math.max(5, ...blocks.map((block) => block.day)),
    conflictCount: 0,
    conflicts: [],
    ...overrides,
  };
}

export function lectureListFor(workspace: Workspace) {
  const { courses, allTerms } = overviewFor(workspace);
  return {
    courses,
    allTerms,
    nextByCourse: {},
    exams: [],
    examGroups: { upcomingKeys: [], classKeys: [], endedKeys: [] },
  };
}

/** The read models the shell's own pages ask for, from the live store. */
export const shellQueries: QueryTable = {
  workspaceOverview: (_query, core) => overviewFor(core.workspace),
  planningWeek: (_query, core) => planningWeekFor(core.workspace),
  lectureList: (_query, core) => lectureListFor(core.workspace),
};

/** Core's `todayAgenda` for a teaching day with nothing on it. */
export function todayAgendaFor(
  query: unknown,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  const { now } = query as { now: string };
  const today = tokyoDate(new Date());
  return {
    date: today,
    today,
    week: [],
    rows: [],
    importantDates: [],
    calendarNotice: null,
    dayKind: "teachingDay",
    nextClass: null,
    exams: [],
    tasks: emptyTaskView(),
    recent: [],
    moreRecent: [],
    nextBoundary: new Date(Date.parse(now) + 86_400_000).toISOString(),
    ...overrides,
  };
}

/** Core's axis for the default teaching periods. A Core test fails when the
 * file falls behind (`tests/schedule.rs`). */
export const DEFAULT_TIMETABLE_AXIS = timetableAxis as TimetableAxis;

/** Core's `timetableWeeks` for the week asked for: `occurrences` says what
 * each of its seven days holds. */
export function timetableWeekFor(
  query: unknown,
  occurrences: (date: string) => unknown[],
): unknown[] {
  const { monday } = query as { monday: string };
  return [
    {
      monday,
      axis: DEFAULT_TIMETABLE_AXIS,
      agendas: [0, 1, 2, 3, 4, 5, 6].map((offset) => {
        const date = addCivilDays(monday, offset);
        return {
          date,
          occurrences: occurrences(date),
          importantDates: [],
          noClasses: false,
        };
      }),
    },
  ];
}

/** What a scripted host says every schedule answer read: each change but
 * sync freshness. Core names fewer per query (`WorkspaceQuery::reads`); a
 * host that over-reads only refetches more often. */
export const SCHEDULE_READS: WorkspaceChange[] = [
  "courses",
  "materials",
  "assignments",
  "registrations",
  "grades",
  "finder",
  "calendar",
  "exams",
  "plans",
  "events",
  "subscriptions",
  "scheduled-tasks",
  "settings",
];

/** What Core's finder pages read besides the catalog (`FINDER_READS`). */
export const FINDER_READS: WorkspaceChange[] = [
  "courses",
  "registrations",
  "grades",
  "finder",
  "calendar",
  "plans",
  "events",
  "settings",
];
