import { editedRow } from "../../lib/workspace-intents";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import { resolvedTeachingPeriods } from "../../lib/timetable-layout";
import {
  useScheduleQuery,
  type WorkspaceOverview,
} from "../../platform/core-query";
import type { NewEventDraft } from "../../generated/persistence";
import { tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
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
  const canEditSchedule = !editorCourse || Boolean(placement?.canEditSchedule);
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
          canEditSchedule={canEditSchedule}
          deletingPlan={canRemovePlan && !placement?.canDeleteCourse}
          onClose={() => courseEditors.editCourse(null)}
          onSave={async (draft) => {
            await academicIntentOrThrow({
              kind: "saveCourse",
              draft: {
                title: draft.title.trim(),
                instructor: draft.instructor.trim(),
                color: draft.color,
                // The school sets these for its own courses, whose rooms alone
                // the person may change.
                ...(canEditSchedule
                  ? {
                      code: draft.code.trim(),
                      credits: draft.credits,
                      instructionLanguage: draft.language,
                      url: draft.url.trim() || undefined,
                      meetings: draft.meetings,
                    }
                  : { rooms: draft.rooms }),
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
