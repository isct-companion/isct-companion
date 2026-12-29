import { refresh } from "../../api/sync-intents";
import { notify } from "../../stores/notifications";
import type { CourseEntry } from "../../features/lms";
import { TitleRow } from "../../components/TitleRow";
import { LectureDesk } from "./LectureDesk";
import { lazy, Suspense } from "react";
import { workspaceActions } from "../../stores/workspace";
import type { Course, TermId } from "../../lib/model";
import { useRecords, type ShellRecords } from "../../api/records";
import type {
  CoursePlacementActions,
  SyncView,
} from "../../generated/persistence";

const LmsWorkspace = lazy(() =>
  import("../../features/lms").then((module) => ({
    default: module.LmsWorkspace,
  })),
);

function lmsRecordFor(schoolRecords: ShellRecords | undefined, course: Course) {
  const records = schoolRecords?.lmsCourses ?? [];
  return (
    records.find((item) => item.lmsId === course.lmsCourseId) ??
    records.find(
      (item) =>
        (course.offeringId && item.offeringId === course.offeringId) ||
        (course.source.provider === "lms" &&
          String(item.lmsId) === course.source.externalId),
    )
  );
}

export function lectureOpenView(
  active: boolean,
  lectureEntry: CourseEntry | null,
  sourceData: ShellRecords | undefined,
): SyncView | null {
  const openedCourse =
    active && lectureEntry && sourceData
      ? sourceData.courses.find((item) => item.id === lectureEntry.courseId)
      : undefined;
  const openedRecord = openedCourse && lmsRecordFor(sourceData, openedCourse);
  return !active
    ? null
    : openedRecord
      ? { kind: "course", lmsCourseId: openedRecord.lmsId }
      : lectureEntry
        ? null
        : { kind: "assignments" };
}

export function LectureWorkspacePage({
  data,
  placements,
  lectureRailHovered,
  todayTerm,
  retainedLecture,
  active,
  assignmentsRequest,
  openLecture,
  openPastExams,
  openWeb,
  schoolWebAvailable,
}: {
  data: ShellRecords;
  placements: Readonly<Record<string, CoursePlacementActions>>;
  lectureRailHovered: boolean;
  todayTerm: TermId;
  retainedLecture: CourseEntry | null;
  active: boolean;
  assignmentsRequest?: number;
  openLecture: (
    courseId: string,
    context?: Omit<CourseEntry, "courseId" | "request">,
  ) => void;
  openPastExams: (courseId: string) => void;
  openWeb: (url: string) => void;
  schoolWebAvailable: boolean;
}) {
  const schoolRecords = data;
  // Read apart from the shell's records: a sync marks a key read every few
  // seconds, which must not read every course again.
  const freshness = useRecords(["freshness"])?.freshness;
  return (
    <LectureDesk
      railHovered={lectureRailHovered}
      term={todayTerm}
      entry={
        retainedLecture &&
        data.courses.some((c) => c.id === retainedLecture.courseId)
          ? retainedLecture
          : null
      }
      active={active}
      assignmentsRequest={assignmentsRequest}
      select={(courseId, assignmentId, term) =>
        openLecture(courseId, { assignmentId, term })
      }
      renderWorkspace={(entry, active, sidebarToggle) => {
        const course = data.courses.find((c) => c.id === entry.courseId);
        if (!course) return null;
        const record = lmsRecordFor(schoolRecords, course);
        const timetable = placements[course.id]?.timetable;
        return (
          <Suspense
            fallback={
              // The course's own title row, so nothing jumps under the window
              // buttons while the workspace's code loads.
              <TitleRow>
                {sidebarToggle}
                <h1>{course.title}</h1>
              </TitleRow>
            }
          >
            <LmsWorkspace
              course={course}
              entry={entry}
              active={active}
              headerStart={sidebarToggle}
              openPastExams={() => openPastExams(course.id)}
              restoreTimetable={
                timetable?.kind === "lms" && timetable.canRestore
                  ? () =>
                      void workspaceActions
                        .mutate({
                          kind: "setCourseOnTimetable",
                          courseId: course.id,
                          onTimetable: true,
                        })
                        .catch(notify.error)
                  : undefined
              }
              openWeb={(url) => openWeb(url)}
              schoolWebAvailable={schoolWebAvailable}
              refresh={
                record
                  ? () => refresh({ kind: "course", lmsCourseId: record.lmsId })
                  : undefined
              }
              lmsCourseId={record && String(record.lmsId)}
              updatedAt={
                record
                  ? freshness?.[`lms.course/${record.lmsId}`]?.fetchedAt
                  : null
              }
              editLessons={(intent, message, undo) =>
                void workspaceActions
                  .mutate(intent)
                  .then(
                    () =>
                      notify.undoable(
                        message,
                        () =>
                          void workspaceActions
                            .mutate(undo)
                            .catch(notify.error),
                      ),
                    notify.error,
                  )
              }
            />
          </Suspense>
        );
      }}
    />
  );
}
