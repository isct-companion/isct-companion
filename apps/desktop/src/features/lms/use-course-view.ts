import { useMemo } from 'react'
import { useScheduleQueries, useScheduleQuery } from '@app/api/core-query'
import type { LessonContent } from '@app/generated/persistence'
import { useClock } from '@app/hooks/use-clock'
import type { Material } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'

/**
 * A section as Core lays it out (`courseContent`), keyed by its LMS section
 * id (its number in a course without an LMS record) and named by its title.
 */
export type Section = Omit<LessonContent, 'title'> & {
  id: number
  title: string
}

export type CourseView = ReturnType<typeof useCourseView>

interface CourseViewOptions {
  active: boolean
  original: boolean
  query: string
}

/** What Core knows of a course, as its workspace shows it: its pages and
 * exams, its sections in the language asked for, its assignments, and what a
 * search in it finds. */
export function useCourseView(
  courseId: string,
  allMaterials: Material[],
  { active, original, query }: CourseViewOptions
) {
  const records = useSharedRecords()
  // The course's records by id: what a row shows of its material (file
  // type, folder files, announcements) and the document it opens.
  const materials = useMemo(
    () =>
      new Map(
        allMaterials.filter((m) => m.courseId === courseId).map((m) => [m.id, m] as const)
      ),
    [allMaterials, courseId]
  )
  const now = useClock(active)
  const courseDetail = useScheduleQuery({ kind: 'courseDetail', courseId, now }).value
  const assignments = useMemo(
    () => records.assignments.filter((a) => a.courseId === courseId && !a.hidden),
    [records.assignments, courseId]
  )
  const assignmentsById = useMemo(
    () => new Map(assignments.map((a) => [a.id, a] as const)),
    [assignments]
  )
  const assignmentsIn = (ids: string[]) =>
    ids.flatMap((id) => assignmentsById.get(id) ?? [])
  // The LMS text and files of each assignment, as Core reads them.
  const detailState = useScheduleQueries(
    assignments.map((a) => ({ kind: 'assignmentDetail', assignmentId: a.id })),
    assignments.length > 0
  )
  const details = useMemo(
    () =>
      new Map(
        (detailState.value ?? []).flatMap((detail) =>
          detail ? [[detail.assignmentId, detail] as const] : []
        )
      ),
    [detailState.value]
  )
  const contentQuery = useScheduleQuery({ kind: 'courseContent', courseId, now })
  const content = contentQuery.value
  // Arriving waits for Core's first answer, which says where the course is.
  const contentRead = content !== undefined || contentQuery.error != null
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
    [content, original]
  )
  const lessons = useMemo(
    () => sections.filter((section) => section.number != null),
    [sections]
  )
  // The lesson the course is at.
  const atIndex = lessons.findIndex(
    (lesson) => lesson.section === content?.currentSection
  )
  const at: Section | undefined = lessons[atIndex]
  const searchText = (id: string) => {
    const text = content?.searchText?.[id]
    return (original ? text?.original : null) ?? text?.preferred ?? ''
  }
  const taskView = useScheduleQuery({ kind: 'taskView', now }).value
  const pendingAssignmentIds = useMemo(
    () => new Set(taskView?.pendingIds ?? []),
    [taskView]
  )
  // Core finds what a search shows (`CourseSearch`): section text, items,
  // and assignment titles and descriptions. Until its first answer the
  // outline stays whole; a new answer replaces the last one when it lands.
  const searching = query.trim()
  const found = useScheduleQuery(
    { kind: 'courseSearch', courseId, query: searching },
    Boolean(searching)
  ).value
  const hits = useMemo(
    () =>
      searching && found
        ? {
            sections: new Set(found.sections),
            materials: new Set(found.materialIds),
            assignments: new Set(found.assignmentIds),
          }
        : undefined,
    [searching, found]
  )
  const shownAssignments = (ids: string[]) =>
    assignmentsIn(ids).filter((a) => !hits || hits.assignments.has(a.id))
  return {
    now,
    courseDetail,
    materials,
    assignments,
    shownAssignments,
    /** Assignments outside any section get one rail entry of their own. */
    hasActivities: assignmentsIn(content?.otherAssignmentIds ?? []).length > 0,
    details,
    content,
    contentRead,
    sections,
    lessons,
    atIndex,
    at,
    searchText,
    taskView,
    pendingAssignmentIds,
    searching,
    hits,
  }
}
