import { useMemo } from "react";
import type { CourseSearch } from "../../generated/persistence";
import type { Course, Workspace } from "../../lib/model";
import {
  useScheduleQueries,
  useScheduleQuery,
  type AssignmentDetail,
  type CourseContent,
  type CourseDetail,
  type TaskView,
} from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import type { Section } from "./useOutlineReading";

export type CourseView = ReturnType<typeof useCourseView>;

/** What Core knows of a course, as its workspace shows it: its pages and
 * exams, its sections in the language asked for, its assignments, and what a
 * search in it finds. */
export function useCourseView(
  course: Course,
  data: Workspace,
  {
    active,
    original,
    query,
  }: { active: boolean; original: boolean; query: string },
) {
  // The course's records by id: what a row shows of its material (file
  // type, folder files, announcements) and the document it opens.
  const materials = useMemo(
    () =>
      new Map(
        data.materials
          .filter((m) => m.courseId === course.id)
          .map((m) => [m.id, m] as const),
      ),
    [data.materials, course.id],
  );
  const now = useClock(active);
  const courseDetail = useScheduleQuery<CourseDetail>({
    kind: "courseDetail",
    courseId: course.id,
    now,
  }).value;
  const assignments = useMemo(
    () => data.assignments.filter((a) => a.courseId === course.id && !a.hidden),
    [data.assignments, course.id],
  );
  const assignmentsById = useMemo(
    () => new Map(assignments.map((a) => [a.id, a] as const)),
    [assignments],
  );
  const assignmentsIn = (ids: string[]) =>
    ids.flatMap((id) => assignmentsById.get(id) ?? []);
  // The LMS text and files of each assignment, as Core reads them.
  const detailState = useScheduleQueries<(AssignmentDetail | null)[]>(
    assignments.map((a) => ({ kind: "assignmentDetail", assignmentId: a.id })),
    assignments.length > 0,
  );
  const details = useMemo(
    () =>
      new Map(
        (detailState.value ?? []).flatMap((detail) =>
          detail ? [[detail.assignmentId, detail] as const] : [],
        ),
      ),
    [detailState.value],
  );
  const contentQuery = useScheduleQuery<CourseContent>({
    kind: "courseContent",
    courseId: course.id,
    now,
  });
  const content = contentQuery.value;
  // Arriving waits for Core's first answer, which says where the course is.
  const contentRead = content !== undefined || contentQuery.error != null;
  const sections: Section[] = useMemo(
    () =>
      (content?.lessons ?? []).map((lesson) => ({
        ...lesson,
        id: lesson.sectionId ?? lesson.section,
        title: lesson.title || lesson.label,
        summaryHtml: original
          ? (lesson.originalSummaryHtml ?? lesson.summaryHtml)
          : lesson.summaryHtml,
        items: original
          ? lesson.items.map((item) => ({
              ...item,
              bodyHtml: item.originalBodyHtml ?? item.bodyHtml,
            }))
          : lesson.items,
      })),
    [content, original],
  );
  const lessons = useMemo(
    () => sections.filter((section) => section.number != null),
    [sections],
  );
  const searchText = (id: string) => {
    const text = content?.searchText?.[id];
    return (
      (original ? (text?.original ?? text?.preferred) : text?.preferred) ?? ""
    );
  };
  const taskView = useScheduleQuery<TaskView>({
    kind: "taskView",
    now,
  }).value;
  const pendingAssignmentIds = useMemo(
    () => new Set(taskView?.pendingIds ?? []),
    [taskView],
  );
  // Core finds what a search shows (`CourseSearch`): section text, items,
  // and assignment titles and descriptions. Until its first answer the
  // outline stays whole; a new answer replaces the last one when it lands.
  const searching = query.trim();
  const found = useScheduleQuery<CourseSearch | null>(
    { kind: "courseSearch", courseId: course.id, query: searching },
    Boolean(searching),
  ).value;
  const hits = useMemo(
    () =>
      searching && found
        ? {
            sections: new Set(found.sections),
            materials: new Set(found.materialIds),
            assignments: new Set(found.assignmentIds),
          }
        : undefined,
    [searching, found],
  );
  const shownAssignments = (ids: string[]) =>
    assignmentsIn(ids).filter((a) => !hits || hits.assignments.has(a.id));
  return {
    now,
    courseDetail,
    materials,
    assignments,
    assignmentsIn,
    shownAssignments,
    details,
    content,
    contentRead,
    sections,
    lessons,
    searchText,
    taskView,
    pendingAssignmentIds,
    searching,
    hits,
  };
}
