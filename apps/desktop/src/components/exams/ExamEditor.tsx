import { Button, Select, TextInput } from "../ui";
import { useEffect, useState } from "react";
import { useSubmissionGuard } from "../use-submission-guard";
import type { ExamAssociation, ExamView } from "../../generated/persistence";
import { useScheduleQuery } from "../../platform/core-query";
import { workspaceActions } from "../../store/workspace";
import { notify } from "../notifications/notify";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import "./exams.css";

const timeRange = (start: string | null, end: string | null) =>
  start && end ? `${start}–${end}` : t("exam.timeNotAnnounced");

/** All exam surfaces use the same editor. One Save applies the course link
 * and the schedule form together; the form saves only what differs from the
 * published exam, so later source corrections still reach every field the
 * user left alone. */
export function ExamEditor({
  exam,
  onSaved,
  onRemoved,
}: {
  exam: ExamView;
  onSaved?: () => void;
  onRemoved?: () => void;
}) {
  const { busy: saving, error, run: submit } = useSubmissionGuard();
  const [saved, setSaved] = useState(false);
  // The course chosen but not saved yet; undefined keeps the saved link.
  const [pendingCourse, setPendingCourse] = useState<string>();
  useEffect(() => {
    setPendingCourse(undefined);
    setSaved(false);
  }, [exam.key]);
  // A session marked on the calendar is its own course's; it has no link.
  const published = exam.origin === "published";
  const courseId = pendingCourse ?? exam.courseId ?? "";
  const linkChanged = published && courseId !== (exam.courseId ?? "");
  const association = useScheduleQuery<ExamAssociation>(
    {
      kind: "examAssociation",
      examKey: exam.key,
      courseId: courseId || null,
    },
    published,
  );
  const run = (
    intent: Parameters<typeof workspaceActions.mutate>[0],
    done?: () => void,
  ) => {
    setSaved(false);
    return submit(async () => {
      await workspaceActions.mutate(intent);
      setSaved(true);
      done?.();
    });
  };
  const edit = (values?: FormData) => {
    const field = (name: string) =>
      String(values?.get(name) ?? "").trim() || undefined;
    void run(
      {
        kind: "editExam",
        examKey: exam.key,
        date: field("date"),
        startTime: field("startTime"),
        endTime: field("endTime"),
        room: field("room"),
      },
      onSaved,
    );
  };
  /** The one Save: the course link first, then the schedule fields when they
   * differ from what is shown (an unchanged form would otherwise settle a
   * published-timetable conflict as "keep mine"). */
  const save = (values: FormData) => {
    const field = (name: string) =>
      String(values.get(name) ?? "").trim() || undefined;
    const schedule = {
      date: field("date"),
      startTime: field("startTime"),
      endTime: field("endTime"),
      room: field("room"),
    };
    const fieldsChanged =
      schedule.date !== (exam.date || undefined) ||
      schedule.startTime !== (exam.startTime || undefined) ||
      schedule.endTime !== (exam.endTime || undefined) ||
      schedule.room !== (exam.room || undefined);
    if (!linkChanged) return edit(values);
    setSaved(false);
    void submit(async () => {
      await workspaceActions.mutate({
        kind: "linkExam",
        examKey: exam.key,
        courseId: courseId || undefined,
      });
      setPendingCourse(undefined);
      if (fieldsChanged)
        await workspaceActions.mutate({
          kind: "editExam",
          examKey: exam.key,
          ...schedule,
        });
      setSaved(true);
      onSaved?.();
    });
  };
  /** Saves these values; Core records today's published facts beside them. */
  const settle = (values: {
    date: string;
    startTime: string | null;
    endTime: string | null;
    room: string;
  }) =>
    void run({
      kind: "editExam",
      examKey: exam.key,
      date: values.date,
      startTime: values.startTime ?? undefined,
      endTime: values.endTime ?? undefined,
      room: values.room || undefined,
    });
  /** Takes the exam off the schedule. Undo puts back what Core changed: the
   * session's mark, or the published exam's course link. */
  const remove = () => {
    const restore: Parameters<typeof workspaceActions.mutate>[0] = published
      ? {
          kind: "linkExam",
          examKey: exam.key,
          courseId: exam.courseId ?? undefined,
        }
      : { kind: "markSession", key: exam.key, mark: exam.kind };
    void run({ kind: "removeExam", examKey: exam.key }, () => {
      onRemoved?.();
      notify.undoable(
        t("exam.examDeleted"),
        () => void workspaceActions.mutate(restore).catch(notify.error),
      );
    });
  };
  const source = exam.source;
  const sourceHint = (changed: boolean, value: string) =>
    changed ? t("exam.sourceValue", { value: value || "—" }) : undefined;
  const conflicts =
    published && courseId ? (association.value?.conflicts ?? []) : [];
  const facts = (value: {
    date: string;
    startTime: string | null;
    endTime: string | null;
    room: string;
  }) =>
    [value.date, timeRange(value.startTime, value.endTime), value.room]
      .filter(Boolean)
      .join(" · ");
  return (
    <div className="examEditor">
      {exam.conflict && (
        <section className="examConflict" role="status">
          <b>
            {t(
              exam.conflict.removed
                ? "exam.noLongerInThePublished"
                : "exam.thePublishedTimetableChangedAfter",
            )}
          </b>
          <p>{t("exam.yourEditValue", { value: facts(exam) })}</p>
          {!exam.conflict.removed && (
            <>
              <p>{t("exam.publishedNowValue", { value: facts(source) })}</p>
              <p>
                {t("exam.whenYouEditedValue", {
                  value: facts(exam.conflict.base),
                })}
              </p>
              <div className="examEditorActions">
                <Button
                  variant="light"
                  disabled={saving}
                  onClick={() => settle(source)}
                >
                  {t("exam.usePublished")}
                </Button>
                <Button
                  variant="subtle"
                  disabled={saving}
                  onClick={() => settle(exam)}
                >
                  {t("exam.keepMine")}
                </Button>
              </div>
            </>
          )}
        </section>
      )}
      {!published && <p>{t("exam.markedOnTheCalendar")}</p>}
      {published && (
        <Select
          label={t("exam.linkedCourse")}
          value={courseId}
          onChange={(value) => {
            setSaved(false);
            setPendingCourse(value);
          }}
          description={
            exam.autoLinked ? t("exam.matchedByCourseCode") : undefined
          }
          data={[
            { value: "", label: t("common.notLinked") },
            ...(association.value?.courses ?? []).map((course) => ({
              value: course.id,
              label: `${course.title} · ${course.code}`,
            })),
          ]}
          searchable
          allowDeselect={false}
          disabled={saving || !association.value}
        />
      )}
      {conflicts.length > 0 && (
        <p className="examEditorNote">
          {t("exam.thisCourseAlsoHasExams", {
            exams: conflicts
              .map((other) => `${other.title || other.code} · ${shownDate(other.date)}`)
              .join(", "),
          })}
        </p>
      )}
      <form
        key={[
          exam.key,
          exam.date,
          exam.startTime,
          exam.endTime,
          exam.room,
        ].join("|")}
        onChange={() => setSaved(false)}
        onSubmit={(event) => {
          event.preventDefault();
          if (!saving) save(new FormData(event.currentTarget));
        }}
      >
        <p>{t("exam.fieldsYouChangeStayYours")}</p>
        {exam.notes && <p>{exam.notes}</p>}
        <TextInput
          name="date"
          type="date"
          label={t("common.date")}
          required
          defaultValue={exam.date}
          description={sourceHint(exam.date !== source.date, source.date)}
        />
        <div className="examEditorTimes">
          <TextInput
            name="startTime"
            type="time"
            label={t("common.startTime")}
            defaultValue={exam.startTime ?? ""}
          />
          <TextInput
            name="endTime"
            type="time"
            label={t("common.endTime")}
            defaultValue={exam.endTime ?? ""}
          />
        </div>
        {(exam.startTime !== source.startTime ||
          exam.endTime !== source.endTime) && (
          <p className="examEditorNote">
            {sourceHint(true, timeRange(source.startTime, source.endTime))}
          </p>
        )}
        <TextInput
          name="room"
          label={t("common.room")}
          defaultValue={exam.room}
          description={sourceHint(exam.room !== source.room, source.room)}
        />
        <div className="examEditorActions">
          {(!published || exam.courseId) && (
            <Button
              variant="subtle"
              color="red"
              disabled={saving}
              onClick={remove}
            >
              {t("common.delete")}
            </Button>
          )}
          {exam.edited && (
            <Button variant="subtle" disabled={saving} onClick={() => edit()}>
              {t("exam.resetToSource")}
            </Button>
          )}
          <Button type="submit" loading={saving}>
            {t("common.save")}
          </Button>
        </div>
        {/* Under the buttons, so a retried Save stays where it was. */}
        {(error || association.error) && (
          <p role="alert">{error || association.error}</p>
        )}
        {saved && <p role="status">{t("exam.examSaved")}</p>}
      </form>
    </div>
  );
}
