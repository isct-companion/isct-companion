import { errorCode } from "../../platform/native-error";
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
  // The one conflict a course's or event's own save meets: it was deleted
  // while the form was open.
  const unlessDeleted = async (write: Promise<unknown>, close: () => void) => {
    try {
      await write;
      close();
      return true;
    } catch (error) {
      if (errorCode(error) !== "conflict") throw error;
      close();
      notify.info(t("timetable.deletedElsewhere"));
      return false;
    }
  };
  const closeCourse = () => courseEditors.editCourse(null);
  const closeEvent = () => courseEditors.editEvent(null);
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
          onClose={closeCourse}
          onSave={async (draft) => {
            const write = academicIntentOrThrow({
              kind: "saveCourse",
              draft: {
                title: draft.title?.trim(),
                code: draft.code?.trim(),
                instructor: draft.instructor?.trim(),
                credits: draft.credits,
                instructionLanguage: draft.language,
                color: draft.color,
                // Emptied, it is cleared.
                url:
                  draft.url === undefined
                    ? undefined
                    : draft.url.trim() || null,
                meetings: draft.meetings,
                rooms: draft.rooms,
                onTimetable: draft.onTimetable,
              },
              termId: editorCourse?.termId ?? courseEditor.term,
              courseId: editorCourse?.id,
            });
            if (await unlessDeleted(write, closeCourse))
              notify.info(
                t(courseEditor.course ? "app.courseSaved" : "app.courseAdded"),
              );
          }}
          onDelete={
            editorCourse && (placement?.canDeleteCourse || canRemovePlan)
              ? async () => {
                  const write = academicIntentOrThrow(
                    placement?.canDeleteCourse
                      ? {
                          kind: "deleteCourseBatch",
                          courseIds: [editorCourse.id],
                        }
                      : {
                          kind: "removeCatalogPlans",
                          courseIds: [editorCourse.id],
                          termId: courseEditor.term,
                        },
                  );
                  if (await unlessDeleted(write, closeCourse))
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
          onClose={closeEvent}
          onSave={async (draft) => {
            const write = academicIntentOrThrow({
              kind: "saveEvent",
              draft,
              termId: eventEditor.term,
              eventId: eventEditor.event?.id,
            });
            if (await unlessDeleted(write, closeEvent))
              notify.info(t("app.eventSaved"));
          }}
          onDelete={
            eventEditor.event
              ? async () => {
                  const write = academicIntentOrThrow({
                    kind: "deleteEvent",
                    eventId: eventEditor.event!.id,
                  });
                  if (await unlessDeleted(write, closeEvent))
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
