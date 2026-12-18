import { editedRow } from "../../lib/workspace-intents";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import { resolvedTeachingPeriods } from "../../lib/timetable-layout";
import {
  useScheduleQuery,
  type WorkspaceOverview,
} from "../../platform/core-query";
import type {
  AssignmentBoard,
  NewEventDraft,
} from "../../generated/persistence";
import { tokyoDate } from "../../lib/civil-date";
import { useClock, wallNow } from "../../platform/use-clock";
import type { ShellRecords } from "../../platform/records";
import type { Assignment, Course } from "../../lib/model";
import { courseEditors, useCourseEditors } from "../../store/course-editors";
import type { workspaceActions } from "../../store/workspace";
import {
  CourseEditor,
  CustomDeadlineEditor,
  EventEditor,
  TermDialog,
} from "./editors";
import { IntensiveEditor } from "./IntensiveEditor";

/** The deadline editor, offering the courses Core lists for a deadline
 * (`AssignmentBoard.courseChoices`). */
function DeadlineEditor({
  assignment,
  course,
  academicIntentOrThrow,
}: {
  assignment?: Assignment;
  /** The deadline's own course: offered even when it is not of this
   * quarter. */
  course?: Course;
  academicIntentOrThrow: typeof workspaceActions.mutate;
}) {
  const now = useClock();
  const board = useScheduleQuery<AssignmentBoard>({
    kind: "assignmentBoard",
    now,
    term: null,
  }).value;
  const close = () => courseEditors.editDeadline(null);
  const choices = board?.courseChoices ?? [];
  return (
    <CustomDeadlineEditor
      assignment={assignment}
      courseId={course?.id}
      courses={
        course && !choices.some((choice) => choice.courseId === course.id)
          ? [
              { courseId: course.id, title: course.title, color: course.color },
              ...choices,
            ]
          : choices
      }
      onClose={close}
      onSave={async (draft) => {
        await academicIntentOrThrow({
          kind: "saveCustomDeadline",
          ...draft,
          existingId: assignment?.id,
        });
        close();
        notify.info(t("assignments.deadlineSaved"));
      }}
      onDelete={
        assignment
          ? async () => {
              await academicIntentOrThrow({
                kind: "deleteCustomDeadline",
                assignmentId: assignment.id,
              });
              close();
              notify.info(t("assignments.deadlineDeleted"));
            }
          : undefined
      }
    />
  );
}

/** The course, event, deadline, intensive-dates and new-term editors. The shell mounts
 * this once; pages open an editor through `courseEditors`. */
export function CourseEditors({
  data,
  workspaceView,
  academicIntentOrThrow,
}: {
  data: ShellRecords;
  workspaceView: WorkspaceOverview;
  academicIntentOrThrow: typeof workspaceActions.mutate;
}) {
  const {
    course: courseEditor,
    event: eventEditor,
    deadline: deadlineEditor,
    intensiveCourseId,
    addingTerm,
  } = useCourseEditors();
  const intensiveCourse = intensiveCourseId
    ? data.courses.find((item) => item.id === intensiveCourseId)
    : undefined;
  const editorCourse = courseEditor?.course;
  const placement = editorCourse
    ? workspaceView.placements[editorCourse.id]
    : undefined;
  const canRemovePlan =
    workspaceView.term === courseEditor?.term && placement?.canRemovePlan;
  const owned = !editorCourse || Boolean(placement?.owned);
  const currentTerm = workspaceView.currentTerm;
  // A new event starts as Core lays it out: the cell's day and periods when
  // a timetable cell asked for it, else today's weekday at 5–6限.
  const adding = eventEditor && !eventEditor.event ? eventEditor : undefined;
  const fresh = useScheduleQuery<NewEventDraft>(
    {
      kind: "newEventDraft",
      date: tokyoDate(new Date(wallNow())),
      weekday: adding?.slot?.day ?? null,
      periods: adding?.slot?.periods ?? null,
    },
    Boolean(adding),
  );
  // Without Core's answer the editor still opens, with nothing chosen.
  const freshReady = !adding || !fresh.pending || Boolean(fresh.error);
  return (
    <>
      {intensiveCourse && (
        <IntensiveEditor
          opened
          value={data.intensiveSchedules.find(
            (item) => item.courseId === intensiveCourse.id,
          )}
          close={() => courseEditors.editIntensive(null)}
          save={async (value, editing) => {
            await academicIntentOrThrow({
              kind: "saveIntensiveSchedule",
              courseId: intensiveCourse.id,
              draft: value,
              editing,
            });
            courseEditors.editIntensive(null);
            notify.info(t("app.intensiveDatesSaved"));
          }}
        />
      )}
      {courseEditor && (
        <CourseEditor
          key={courseEditor.course?.id ?? "new"}
          course={courseEditor.course}
          teachingPeriods={resolvedTeachingPeriods(
            data.academicProfile.teachingPeriods,
          )}
          term={courseEditor.term}
          timetable={
            editorCourse
              ? (placement?.timetable ?? null)
              : { kind: "manual", visible: true }
          }
          owned={owned}
          deletingPlan={canRemovePlan && !owned}
          onClose={() => courseEditors.editCourse(null)}
          onSave={async (draft) => {
            await academicIntentOrThrow({
              kind: "saveCourse",
              draft: {
                title: draft.title.trim(),
                instructor: draft.instructor.trim(),
                color: draft.color,
                onTimetable: draft.onTimetable,
                // Core refuses what the school sets.
                ...(owned && {
                  code: draft.code.trim(),
                  credits: draft.credits,
                  instructionLanguage: draft.language,
                  url: draft.url.trim() || undefined,
                  meetings: draft.meetings,
                }),
              },
              termId: editorCourse?.termId ?? courseEditor.term,
              editing: editorCourse && editedRow(editorCourse),
            });
            courseEditors.editCourse(null);
            notify.info(
              courseEditor.course ? t("app.courseSaved") : t("app.courseAdded"),
            );
          }}
          onDelete={
            editorCourse && (placement?.owned || canRemovePlan)
              ? async () => {
                  await academicIntentOrThrow(
                    placement?.owned
                      ? {
                          kind: "deleteCourseBatch",
                          courses: [editedRow(editorCourse)],
                        }
                      : {
                          kind: "removeCatalogPlans",
                          courseIds: [editorCourse.id],
                          termId: courseEditor.term,
                        },
                  );
                  courseEditors.editCourse(null);
                  notify.info(
                    t(
                      placement?.owned
                        ? "app.courseDeleted"
                        : "courses.coursePlanRemoved",
                    ),
                  );
                }
              : undefined
          }
        />
      )}
      {eventEditor && freshReady && (
        <EventEditor
          key={
            eventEditor.event?.id ??
            `new:${eventEditor.slot?.day}:${eventEditor.slot?.periods}`
          }
          event={eventEditor.event}
          defaults={adding ? fresh.value : undefined}
          term={eventEditor.term}
          onClose={() => courseEditors.editEvent(null)}
          onSave={async (draft) => {
            await academicIntentOrThrow({
              kind: "saveEvent",
              draft,
              termId: eventEditor.term,
              editing: eventEditor.event && editedRow(eventEditor.event),
            });
            courseEditors.editEvent(null);
            notify.info(t("app.eventSaved"));
          }}
          onDelete={
            eventEditor.event
              ? async () => {
                  await academicIntentOrThrow({
                    kind: "deleteEvent",
                    event: editedRow(eventEditor.event!),
                  });
                  courseEditors.editEvent(null);
                  notify.info(t("app.eventDeleted"));
                }
              : undefined
          }
        />
      )}
      {deadlineEditor && (
        <DeadlineEditor
          key={deadlineEditor.assignment?.id ?? "new"}
          assignment={deadlineEditor.assignment}
          course={data.courses.find(
            (item) =>
              !item.deletedAt &&
              item.id ===
                (deadlineEditor.assignment?.courseId ??
                  deadlineEditor.courseId),
          )}
          academicIntentOrThrow={academicIntentOrThrow}
        />
      )}
      {addingTerm && (
        <TermDialog
          existing={workspaceView.allTerms}
          defaultYear={Number(currentTerm.slice(0, 4))}
          onClose={() => courseEditors.addTerm(false)}
          onAdd={async (term) => {
            try {
              await academicIntentOrThrow({ kind: "addTerm", termId: term });
              courseEditors.addTerm(false);
            } catch (error) {
              notify.error(error);
            }
          }}
        />
      )}
    </>
  );
}
