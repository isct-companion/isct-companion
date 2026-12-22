import { t } from "../i18n";
import { getDesktopBridge } from "./desktop-bridge";
import { useViewQuery, type QueryState, type ViewAnswer } from "./view-query";
import type {
  AcademicProfile,
  CalendarException,
  ImportantDate,
  TermId,
} from "../lib/model";

import type * as Protocol from "../generated/persistence";
import type { WorkspaceQuery } from "../generated/persistence";
// Fields with serde defaults may be omitted by shells; all other request fields
// are checked against the generated Core protocol.
type Defaulted = "options" | "scope" | "locale";
type OptionalDefaults<T> = T extends { kind: string }
  ? Omit<T, Defaulted> & Partial<Pick<T, Extract<keyof T, Defaulted>>>
  : never;
export type ScheduleQuery = OptionalDefaults<WorkspaceQuery>;

/** These fields use serde's skip_serializing_if: Option::is_none. */
type OmittedNulls<T> = {
  [K in keyof T as null extends T[K] ? never : K]: T[K];
} & { [K in keyof T as null extends T[K] ? K : never]?: Exclude<T[K], null> };
export type ScheduleOccurrence = OmittedNulls<Protocol.Occurrence>;
export type QuarterRange = OmittedNulls<Protocol.QuarterRange>;
/** An important date as read models show it: its label in the content
 * language. */
export type ImportantDateView = Omit<ImportantDate, "label"> & {
  label: string;
};
export type DatedAgenda = {
  date: string;
  occurrences: ScheduleOccurrence[];
  importantDates: ImportantDateView[];
  noClasses: boolean;
  calendarNotice?: string;
};
type ScheduleOverviewFields = {
  term: TermId;
  allTerms: TermId[];
  range: QuarterRange | null;
};
export type WorkspaceOverview = Omit<
  Protocol.WorkspaceOverview,
  | keyof ScheduleOverviewFields
  | "currentTerm"
  | "selectedTerm"
  | "todayTerm"
  | "coursesTerm"
> &
  ScheduleOverviewFields & {
    currentTerm: TermId;
    selectedTerm: TermId;
    todayTerm: TermId;
    coursesTerm: TermId;
  };
export type LectureList = Omit<Protocol.LectureList, "allTerms"> &
  Pick<ScheduleOverviewFields, "allTerms">;
export type TimetablePage = Omit<Protocol.TimetablePage, "agendas"> & {
  agendas: DatedAgenda[];
};
export type TodayAgendaRow = Omit<Protocol.AgendaRow, "occurrence"> & {
  occurrence: ScheduleOccurrence;
};
export type TodayAgenda = Omit<
  Protocol.TodayAgenda,
  "rows" | "nextClass" | "importantDates"
> & {
  rows: TodayAgendaRow[];
  nextClass: ScheduleOccurrence | null;
  importantDates: ImportantDateView[];
};
export type PlanningWeek = Omit<Protocol.PlanningWeek, "days"> & {
  days: { day: number; blocks: ScheduleOccurrence[] }[];
};
export type AcademicYearIndex = Protocol.AcademicYearIndex;
export type TaskView = Protocol.TaskView;
export type CourseDetail = Protocol.CourseDetail;
export type CourseContent = Protocol.CourseContent;
export type AssignmentDetail = Protocol.AssignmentDetail;
export type AssignmentAttachment = Protocol.AssignmentAttachment;
export type TimetableAxis = Protocol.TimetableAxis;
export type CalendarOrigin = "official" | "own" | "changed" | "estimated";
export type CalendarDayView = {
  date: string;
  type: "holiday" | "no-class" | "replacement" | "break";
  replacementDay?: number;
  label: string;
  origin: Exclude<CalendarOrigin, "estimated">;
  official?: {
    type: "holiday" | "no-class" | "replacement" | "break";
    replacementDay?: number;
    label: string;
  };
  exception?: CalendarException;
};
export type AcademicYearCalendar = {
  year: number;
  quarters: {
    quarter: "1Q" | "2Q" | "3Q" | "4Q";
    from: string;
    to: string;
    origin: Exclude<CalendarOrigin, "changed">;
  }[];
  days: CalendarDayView[];
  importantDates: ImportantDateView[];
  published: boolean;
};
export type { AcademicProfile };

/** The answers to `queries` from one database snapshot, and what they read. */
export async function scheduleAnswers<T extends unknown[]>(
  queries: readonly ScheduleQuery[],
): Promise<ViewAnswer<T>> {
  const bridge = getDesktopBridge();
  if (!bridge) throw new Error(t("coreQuery.scheduleDataRequiresTheNative"));
  const response = await bridge.scheduleQuery(queries);
  if (
    !Array.isArray(response.values) ||
    !Array.isArray(response.reads) ||
    typeof response.seq !== "number" ||
    !Array.isArray(response.hashes) ||
    response.values.length !== queries.length ||
    response.values.some(
      (result, index) =>
        result.kind !==
        (queries[index].kind === "validateAcademicProfile"
          ? "academicProfile"
          : queries[index].kind),
    )
  )
    throw new Error("Core returned an invalid schedule snapshot.");
  return {
    value: response.values.map((result) => result.value) as T,
    reads: response.reads,
    seq: response.seq,
    hashes: response.hashes,
  };
}

export async function scheduleQueries<T extends unknown[]>(
  queries: readonly ScheduleQuery[],
): Promise<T> {
  return (await scheduleAnswers<T>(queries)).value;
}

export async function scheduleQuery<T>(query: ScheduleQuery): Promise<T> {
  return (await scheduleQueries<[T]>([query]))[0];
}

/** Cache query results, never domain decisions. A new query, or a change
 * Core says they read, owns a new request; late responses cannot replace the
 * currently rendered view. */
export function useScheduleQueries<T extends unknown[]>(
  queries: readonly ScheduleQuery[],
  enabled = true,
): QueryState<T> {
  return useViewQuery(
    ["schedule", queries],
    () => scheduleAnswers<T>(queries),
    enabled,
    !queries.some((query) => query.kind === "timetableWeeks"),
  );
}

export function useScheduleQuery<T>(
  query: ScheduleQuery,
  enabled = true,
): QueryState<T> {
  const state = useScheduleQueries<[T]>([query], enabled);
  return { ...state, value: state.value?.[0] };
}

/** Cache Core's quarter read models together, so navigation never waits for
 * persisting the selected quarter. A revision revalidates in the background. */
export function useTimetableViews(terms: TermId[], enabled: boolean) {
  const state = useScheduleQueries<(WorkspaceOverview | PlanningWeek)[]>(
    terms.flatMap((term): ScheduleQuery[] => [
      { kind: "workspaceOverview", term },
      { kind: "planningWeek", term },
    ]),
    enabled && terms.length > 0,
  );
  const views = new Map<
    TermId,
    { overview: WorkspaceOverview; planning: PlanningWeek }
  >();
  const values = state.value ?? [];
  for (let i = 0; i + 1 < values.length; i += 2) {
    const overview = values[i] as WorkspaceOverview;
    if (!overview || !values[i + 1]) continue;
    views.set(overview.term, {
      overview,
      planning: values[i + 1] as PlanningWeek,
    });
  }
  return views;
}
