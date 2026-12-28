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
/** How the last read went is the sync snapshot's `references` status. */
export type SubscriptionView = {
  year?: number | null;
  enabled: boolean;
  dataUrl?: string | null;
};

/** The answers whose generated type says less than Core sends: a value Core
 * passes on as JSON, or a null it leaves out. */
type RefinedAnswers = {
  workspaceOverview: WorkspaceOverview;
  planningWeek: PlanningWeek;
  timetableWeeks: TimetablePage[];
  lectureList: LectureList;
  academicYear: AcademicYearCalendar;
  academicProfile: AcademicProfile;
  subscriptionViews: Record<Protocol.Subscription["kind"], SubscriptionView>;
  records: Record<string, unknown> & {
    reminderLeadOptions: Protocol.ReminderLeadOptions;
  };
};
type AnswerKind<K> = K extends "validateAcademicProfile"
  ? "academicProfile"
  : K;
/** Core's answer to one query, by its kind. */
export type ScheduleAnswer<Q extends ScheduleQuery> =
  AnswerKind<Q["kind"]> extends infer K
    ? K extends keyof RefinedAnswers
      ? RefinedAnswers[K]
      : Extract<Protocol.WorkspaceQueryResult, { kind: K }>["value"]
    : never;
/** The answers to a list of queries, in its order. */
export type ScheduleAnswers<Q extends readonly ScheduleQuery[]> = {
  -readonly [I in keyof Q]: ScheduleAnswer<Q[I]>;
};

/** The answers to `queries` from one database snapshot, and what they read. */
export async function scheduleAnswers<const Q extends readonly ScheduleQuery[]>(
  queries: Q,
): Promise<ViewAnswer<ScheduleAnswers<Q>>> {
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
    value: response.values.map((result) => result.value) as ScheduleAnswers<Q>,
    reads: response.reads,
    seq: response.seq,
    hashes: response.hashes,
  };
}

export async function scheduleQueries<const Q extends readonly ScheduleQuery[]>(
  queries: Q,
): Promise<ScheduleAnswers<Q>> {
  return (await scheduleAnswers(queries)).value;
}

export async function scheduleQuery<const Q extends ScheduleQuery>(
  query: Q,
): Promise<ScheduleAnswer<Q>> {
  return (await scheduleQueries([query]))[0];
}

/** Cache query results, never domain decisions. A new query, or a change
 * Core says they read, owns a new request; late responses cannot replace the
 * currently rendered view. */
export function useScheduleQueries<const Q extends readonly ScheduleQuery[]>(
  queries: Q,
  enabled = true,
): QueryState<ScheduleAnswers<Q>> {
  return useViewQuery(
    ["schedule", queries],
    () => scheduleAnswers(queries),
    enabled,
    !queries.some((query) => query.kind === "timetableWeeks"),
  );
}

export function useScheduleQuery<const Q extends ScheduleQuery>(
  query: Q,
  enabled = true,
): QueryState<ScheduleAnswer<Q>> {
  const state = useScheduleQueries([query], enabled);
  return { ...state, value: state.value?.[0] };
}

/** Cache Core's quarter read models together, so navigation never waits for
 * persisting the selected quarter. A revision revalidates in the background. */
export function useTimetableViews(terms: TermId[], enabled: boolean) {
  const state = useScheduleQueries(
    terms.flatMap((term) => [
      { kind: "workspaceOverview" as const, term },
      { kind: "planningWeek" as const, term },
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
