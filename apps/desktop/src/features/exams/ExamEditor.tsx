import {
  Alert,
  Button,
  Group,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { isNotEmpty, useForm } from "@mantine/form";
import { useEffect, useRef, useState } from "react";
import { FormActions } from "../../components/ui";
import {
  focusFirstError,
  useFormGuard,
} from "../../hooks/use-submission-guard";
import type { ExamView } from "../../generated/persistence";
import { useScheduleQuery } from "../../api/core-query";
import { workspaceActions } from "../../stores/workspace";
import { notify } from "../../stores/notifications";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";

const timeRange = (start: string | null, end: string | null) =>
  start && end ? `${start}–${end}` : t("exam.timeNotAnnounced");

/** `courseId` is the course chosen but not saved yet; undefined keeps the
 * saved link. */
type ExamForm = {
  courseId?: string;
  date: string;
  startTime: string;
  endTime: string;
  room: string;
};
/** The schedule fields as Core takes them: an empty one is left out. */
const scheduleOf = ({ date, startTime, endTime, room }: ExamForm) => ({
  date: date.trim() || undefined,
  startTime: startTime.trim() || undefined,
  endTime: endTime.trim() || undefined,
  room: room.trim() || undefined,
});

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
  const { date, room } = exam;
  const startTime = exam.startTime ?? "";
  const endTime = exam.endTime ?? "";
  const element = useRef<HTMLFormElement>(null);
  /** A half-typed time reads as an empty one, which would clear the time. */
  const unfinished = (name: string) => {
    const field = element.current?.elements.namedItem(name);
    return (
      field instanceof HTMLInputElement &&
      field.validity.badInput &&
      t("forms.wholeTime")
    );
  };
  const {
    submitting: saving,
    setValues,
    ...form
  } = useForm<ExamForm>({
    initialValues: { courseId: undefined, date, startTime, endTime, room },
    // Saving changes the exam, and so the values, before it may still fail.
    clearInputErrorOnChange: false,
    validate: {
      date: isNotEmpty(t("forms.required")),
      startTime: () => unfinished("startTime"),
      endTime: () => unfinished("endTime"),
    },
  });
  // The fields start again from an exam that changed.
  useEffect(
    () => setValues({ date, startTime, endTime, room }),
    [setValues, date, startTime, endTime, room],
  );
  const submit = useFormGuard(form);
  const [saved, setSaved] = useState(false);
  // A session marked on the calendar is its own course's; it has no link.
  const published = exam.origin === "published";
  const courseId = form.values.courseId ?? exam.courseId ?? "";
  const linkChanged = published && courseId !== (exam.courseId ?? "");
  const association = useScheduleQuery(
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
  /** Without values, every field follows the published exam again. */
  const edit = (values?: ReturnType<typeof scheduleOf>) =>
    run({ kind: "editExam", examKey: exam.key, ...values }, onSaved);
  /** The one Save: the course link first, then the schedule fields, which
   * Core saves only when they differ from what the exam shows (`ifChanged`):
   * an unchanged form would otherwise settle a published-timetable conflict
   * as "keep mine". */
  const save = (values: ExamForm) => {
    const schedule = scheduleOf(values);
    if (!linkChanged) return edit(schedule);
    setSaved(false);
    return submit(async () => {
      await workspaceActions.mutate({
        kind: "linkExam",
        examKey: exam.key,
        courseId: courseId || undefined,
      });
      form.setFieldValue("courseId", undefined);
      await workspaceActions.mutate({
        kind: "editExam",
        examKey: exam.key,
        ...schedule,
        ifChanged: true,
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
    <Stack>
      {exam.conflict && (
        <Alert
          color="warn"
          role="status"
          title={t(
            exam.conflict.removed
              ? "exam.noLongerInThePublished"
              : "exam.thePublishedTimetableChangedAfter",
          )}
        >
          <Text size="sm">
            {t("exam.yourEditValue", { value: facts(exam) })}
          </Text>
          {!exam.conflict.removed && (
            <>
              <Text size="sm">
                {t("exam.publishedNowValue", { value: facts(source) })}
              </Text>
              <Text size="sm">
                {t("exam.whenYouEditedValue", {
                  value: facts(exam.conflict.base),
                })}
              </Text>
              <Group gap="space4" mt="space3">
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
              </Group>
            </>
          )}
        </Alert>
      )}
      {!published && (
        <Text size="sm" c="muted">
          {t("exam.markedOnTheCalendar")}
        </Text>
      )}
      {published && (
        <Stack gap="space2">
          <Select
            label={t("exam.linkedCourse")}
            value={courseId}
            onChange={(value) => {
              setSaved(false);
              form.setFieldValue("courseId", value ?? undefined);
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
            disabled={saving || !association.value}
          />
          {conflicts.length > 0 && (
            <Text size="sm" c="muted">
              {t("exam.thisCourseAlsoHasExams", {
                exams: conflicts
                  .map(
                    (other) =>
                      `${other.title || other.code} · ${shownDate(other.date)}`,
                  )
                  .join(", "),
              })}
            </Text>
          )}
        </Stack>
      )}
      <form
        ref={element}
        noValidate
        onChange={(event) => {
          setSaved(false);
          const field: EventTarget = event.target;
          if (field instanceof HTMLInputElement)
            form.clearFieldError(field.name);
        }}
        onSubmit={form.onSubmit(save, focusFirstError)}
      >
        <Stack>
          <Text size="sm" c="muted">
            {t("exam.fieldsYouChangeStayYours")}
          </Text>
          {exam.notes && (
            <Text size="sm" c="muted">
              {exam.notes}
            </Text>
          )}
          <TextInput
            name="date"
            type="date"
            label={t("common.date")}
            required
            {...form.getInputProps("date")}
            description={sourceHint(exam.date !== source.date, source.date)}
          />
          <Stack gap="space2">
            <SimpleGrid cols={2} spacing="space6">
              <TextInput
                name="startTime"
                type="time"
                label={t("common.startTime")}
                {...form.getInputProps("startTime")}
              />
              <TextInput
                name="endTime"
                type="time"
                label={t("common.endTime")}
                {...form.getInputProps("endTime")}
              />
            </SimpleGrid>
            {(exam.startTime !== source.startTime ||
              exam.endTime !== source.endTime) && (
              <Text size="sm" c="muted">
                {sourceHint(true, timeRange(source.startTime, source.endTime))}
              </Text>
            )}
          </Stack>
          <TextInput
            name="room"
            label={t("common.room")}
            {...form.getInputProps("room")}
            description={
              sourceHint(exam.room !== source.room, source.room) ??
              exam.roomPlace
            }
          />
          <FormActions
            submitProps={{ loading: saving }}
            start={
              <>
                {(!published || exam.courseId) && (
                  <Button
                    variant="subtle"
                    color="danger"
                    disabled={saving}
                    onClick={remove}
                  >
                    {t("common.delete")}
                  </Button>
                )}
                {exam.edited && (
                  <Button
                    variant="subtle"
                    disabled={saving}
                    onClick={() => void edit()}
                  >
                    {t("exam.resetToSource")}
                  </Button>
                )}
              </>
            }
          />
          {/* Under the buttons, so a retried Save stays where it was. */}
          {(form.errors.root || association.error) && (
            <Text size="sm" c="danger" role="alert">
              {form.errors.root || association.error}
            </Text>
          )}
          {saved && (
            <Text size="sm" c="muted" role="status">
              {t("exam.examSaved")}
            </Text>
          )}
        </Stack>
      </form>
    </Stack>
  );
}
