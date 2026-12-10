import { editedRow } from "../../lib/workspace-intents";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import { resolvedTeachingPeriods } from "../../lib/timetable-layout";
import type { WorkspaceOverview } from "../../platform/core-query";
import type { ShellRecords } from "../../platform/records";
import { courseEditors, useCourseEditors } from "../../store/course-editors";
import type { workspaceActions } from "../../store/workspace";
import { CourseEditor, EventEditor, TermDialog } from "./editors";
import { IntensiveEditor } from "./IntensiveEditor";

/** The course, event, intensive-dates and new-term editors. The shell mounts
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
  const currentTerm = workspaceView.currentTerm;
  return (
    <>
      {intensiveCourse && (
        <IntensiveEditor
          opened
          value={data.intensiveSchedules.find(
            (item) => item.courseId === intensiveCourse.id && !item.deletedAt,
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
          deletingPlan={canRemovePlan && !placement?.canDeleteCourse}
          onClose={() => courseEditors.editCourse(null)}
          onSave={async (draft) => {
            await academicIntentOrThrow({
              kind: "saveCourse",
              draft: {
                title: draft.title.trim(),
                code: draft.code.trim(),
                instructor: draft.instructor.trim(),
                credits: draft.credits,
                instructionLanguage: draft.language,
                color: draft.color,
                url: draft.url.trim() || undefined,
                meetings: draft.meetings,
                onTimetable: draft.onTimetable,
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
            editorCourse && (placement?.canDeleteCourse || canRemovePlan)
              ? async () => {
                  await academicIntentOrThrow(
                    placement?.canDeleteCourse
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
                      placement?.canDeleteCourse
                        ? "app.courseDeleted"
                        : "courses.coursePlanRemoved",
                    ),
                  );
                }
              : undefined
          }
        />
      )}
      {eventEditor && (
        <EventEditor
          key={eventEditor.event?.id ?? "new"}
          event={eventEditor.event}
          term={eventEditor.term}
          teachingPeriods={resolvedTeachingPeriods(
            data.academicProfile.teachingPeriods,
          )}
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
