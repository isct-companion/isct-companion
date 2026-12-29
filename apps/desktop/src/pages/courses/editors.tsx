import type { ComponentProps, ReactNode } from "react";
import { CalendarPlus } from "lucide-react";
import {
  COURSE_PALETTE,
  type EventProblem,
  type MeetingProblem,
  type NewEventDraft,
} from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { scheduleQuery } from "../../api/core-query";
import {
  Box,
  Button,
  Checkbox,
  Chip,
  CloseButton,
  ColorInput,
  EmptyState,
  Fieldset,
  Group,
  Input,
  NumberInput,
  Paper,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { isNotEmpty, useForm } from "@mantine/form";
import { Drawer, FormActions, Modal } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import {
  focusField,
  focusFirstError,
  useFormGuard,
} from "../../hooks/use-submission-guard";
import type {
  Course,
  InstructionLanguage,
  Meeting,
  PersonalEvent,
  TermId,
} from "../../lib/model";
import {
  classSlots as teachingClassSlots,
  type ClassSlot,
} from "../../lib/timetable-layout";
import type {
  CourseTimetableControl,
  TeachingPeriod,
} from "../../generated/persistence";
import { dayNames, dayShort } from "../../features/timetable/timetable";

const palette = COURSE_PALETTE;

type MeetingRow = {
  days: number[];
  periods: number[];
  slot: string;
  startTime: string;
  endTime: string;
  room: string;
};

export type CourseDraft = {
  title: string;
  code: string;
  instructor: string;
  credits: number;
  language: InstructionLanguage;
  color: string;
  url: string;
  meetings: Meeting[];
  onTimetable?: boolean;
};

/** The course form's values: a draft whose `onTimetable` is undefined until
 * the person chooses. */
type CourseValues = Omit<CourseDraft, "meetings"> & { meetings: MeetingRow[] };

const periodRangeSlot = (periods: readonly number[]) =>
  `periods:${periods.join(",")}`;

const slotFor = (meeting: Meeting, classSlots: readonly ClassSlot[]) =>
  classSlots.find(
    (slot) =>
      meeting.periods.length === slot.periods.length &&
      meeting.periods.every((period, index) => period === slot.periods[index]),
  )?.label ??
  (meeting.periods.length ? periodRangeSlot(meeting.periods) : "custom");

const rowFromMeeting = (
  meeting: Meeting,
  classSlots: readonly ClassSlot[],
): MeetingRow => {
  const slot = slotFor(meeting, classSlots);
  const teachingSlot = classSlots.find((candidate) => candidate.label === slot);
  return {
    days: [...meeting.days],
    periods: [...meeting.periods],
    slot,
    startTime: teachingSlot?.start ?? meeting.startTime,
    endTime: teachingSlot?.end ?? meeting.endTime,
    room: meeting.room,
  };
};

const blankRow = (classSlots: readonly ClassSlot[]): MeetingRow => ({
  days: [],
  periods: [...classSlots[0].periods],
  slot: classSlots[0].label,
  startTime: classSlots[0].start,
  endTime: classSlots[0].end,
  room: "",
});

function DayChips({
  value,
  disabled,
  onChange,
  "data-path": path,
}: {
  value: number[];
  /** The field's path in its form, for the first chip to take its focus. */
  "data-path"?: string;
  /** A fieldset's own `disabled` stops a chip but does not pale it. */
  disabled?: boolean;
  onChange: (days: number[]) => void;
}) {
  return (
    <Chip.Group
      multiple
      value={value.map(String)}
      onChange={(days) => onChange(days.map(Number).sort((a, b) => a - b))}
    >
      <Group gap="space2" role="group" aria-label={t("courses.weekdays")}>
        {dayNames.map((name, index) => (
          <Chip
            key={name}
            value={String(index + 1)}
            disabled={disabled}
            data-path={index === 0 ? path : undefined}
          >
            {t(dayShort[index])}
          </Chip>
        ))}
      </Group>
    </Chip.Group>
  );
}

function EditorDrawer({
  title,
  subtitle,
  width,
  busy,
  error,
  run,
  onClose,
  onSubmit,
  danger,
  children,
}: {
  title: string;
  subtitle: string;
  width: number;
  busy: boolean;
  /** What Core finds wrong with the form, or why a save failed. */
  error: ReactNode;
  /** The form's `useFormGuard`, which deleting goes through too. */
  run: ReturnType<typeof useFormGuard>;
  onClose: () => void;
  onSubmit: ComponentProps<"form">["onSubmit"];
  /** Deleting, at the far end from the form's own actions. */
  danger?: {
    label: string;
    question: string;
    /** What else goes with it, said before the person confirms. */
    hint?: string;
    confirm: string;
    run: () => Promise<unknown> | void;
  };
  children: ReactNode;
}) {
  return (
    <Drawer
      opened
      busy={busy}
      onClose={onClose}
      position="right"
      size={`min(${width}px, 100%)`}
      title={
        <>
          <Text fw={700}>{title}</Text>
          <Text c="muted" size="xs">
            {subtitle}
          </Text>
        </>
      }
      // Cancel stands at the foot; a second × here would lie under the
      // window's own on Windows.
      withCloseButton={false}
    >
      {/* What is missing shows in its field, not in the webview's bubble. */}
      <Box
        component="form"
        noValidate
        h="100%"
        onSubmit={onSubmit}
        aria-busy={busy}
      >
        <Stack h="100%" gap="space6">
          {/* The fields scroll above the actions, the scrollbar along the
            drawer's edge. `pos` keeps their hidden inputs scrolling with
            them, not with the drawer. */}
          <Box
            flex={1}
            mih={0}
            mx="-space8"
            px="space8"
            pos="relative"
            style={{ overflow: "auto" }}
          >
            <Stack>{children}</Stack>
          </Box>
          <FormActions
            error={error}
            busy={busy}
            onCancel={onClose}
            start={
              danger && (
                <Button
                  variant="light"
                  color="danger"
                  disabled={busy}
                  onClick={async () => {
                    const { question, hint } = danger;
                    if (
                      await confirmAction(hint ?? question, danger.confirm, {
                        title: hint && question,
                      })
                    )
                      void run(danger.run);
                  }}
                >
                  {danger.label}
                </Button>
              )
            }
          />
        </Stack>
      </Box>
    </Drawer>
  );
}

export function CourseEditor({
  course,
  term,
  timetable,
  owned,
  onClose,
  onSave,
  onDelete,
  deletingPlan = false,
  teachingPeriods,
}: {
  course?: Course;
  term: TermId;
  timetable: CourseTimetableControl | null;
  /** Core's `owned`; the school's fields of any other course are read-only. */
  owned: boolean;
  onClose: () => void;
  onSave: (draft: CourseDraft) => Promise<unknown> | void;
  onDelete?: () => Promise<unknown> | void;
  deletingPlan?: boolean;
  teachingPeriods: readonly TeachingPeriod[];
}) {
  const classSlots = teachingClassSlots(teachingPeriods);
  const form = useForm<CourseValues>({
    initialValues: {
      title: course?.title ?? "",
      code: course?.code ?? "",
      instructor: course?.instructor ?? "",
      credits: course?.credits ?? 2,
      language: course?.instructionLanguage ?? "ja",
      color: course?.color ?? palette[0],
      url: course?.url ?? "",
      onTimetable: undefined,
      meetings: course?.meetings.length
        ? course.meetings.map((meeting) => rowFromMeeting(meeting, classSlots))
        : [blankRow(classSlots)],
    },
    // Not `isNotEmpty`, which also refuses the blanks Core takes.
    validate: {
      title: (title) => !title && t("forms.required"),
      code: (code) => owned && !code && t("forms.required"),
    },
  });
  const run = useFormGuard(form);
  const rows = form.values.meetings;
  const onTimetable = form.values.onTimetable ?? timetable?.visible;
  const submit = form.onSubmit((values, event) => {
    const element = event?.currentTarget;
    // A row without weekdays is an unused row of the form, not a meeting.
    const used = values.meetings.filter((row) => row.days.length);
    const meetings: Meeting[] = used.map((row) => ({
      days: row.days,
      periods: [...row.periods],
      startTime: row.startTime,
      endTime: row.endTime,
      room: row.room.trim(),
    }));
    const timetableChange =
      timetable?.kind === "lms" ? values.onTimetable : onTimetable;
    return run(async () => {
      // Core judges the meetings as saving would (`CourseCheck`); saving
      // checks again, so a form Core has not answered for still saves.
      const check = owned
        ? await scheduleQuery({
            kind: "courseCheck",
            meetings,
          })
        : null;
      if (check?.problem) {
        // Core names the meeting by its place among those sent.
        const row = `meetings.${values.meetings.indexOf(used[check.meeting ?? 0])}`;
        form.setFieldError(row, t(MEETING_PROBLEMS[check.problem]));
        focusField(element, `${row}.${MEETING_FIELD[check.problem]}`);
        return;
      }
      await onSave({ ...values, meetings, onTimetable: timetableChange });
    });
  }, focusFirstError);
  return (
    <EditorDrawer
      title={t(course ? "courses.editCourse" : "courses.newCourse")}
      subtitle={term.replace("-", " ")}
      width={560}
      busy={form.submitting}
      error={form.errors.root}
      run={run}
      onClose={onClose}
      onSubmit={submit}
      danger={
        course &&
        onDelete &&
        (deletingPlan
          ? {
              label: t("courses.removeCoursePlan"),
              question: t("courses.removeCoursePlanTitle", {
                title: course.title,
              }),
              confirm: t("common.remove"),
              run: onDelete,
            }
          : {
              label: t("courses.deleteCourse"),
              hint: t("courses.removeThisLocalCourseAnd"),
              question: t("courses.deleteTitleThisCannotBe", {
                title: course.title,
              }),
              confirm: t("common.delete"),
              run: onDelete,
            })
      }
    >
      <TextInput
        data-autofocus
        required
        label={t("courses.title")}
        {...form.getInputProps("title")}
      />
      <SimpleGrid cols={2} spacing="space6">
        <TextInput
          required
          disabled={!owned}
          label={t("courses.code")}
          {...form.getInputProps("code")}
        />
        <NumberInput
          min={0}
          step={0.5}
          disabled={!owned}
          label={t("courses.credits")}
          {...form.getInputProps("credits")}
          onChange={(credits) => form.setFieldValue("credits", Number(credits))}
        />
      </SimpleGrid>
      <TextInput
        label={t("courses.instructor")}
        {...form.getInputProps("instructor")}
      />
      <SimpleGrid cols={2} spacing="space6">
        <Select
          disabled={!owned}
          label={t("common.language")}
          {...form.getInputProps("language")}
          data={[
            { value: "ja", label: t("courses.japanese") },
            { value: "en", label: t("courses.english") },
            { value: "ja-en", label: t("courses.japaneseEnglish") },
            { value: "other", label: t("courses.other") },
          ]}
        />
        <ColorInput
          label={t("courses.color")}
          aria-label={t("courses.customColor")}
          swatches={[...palette]}
          {...form.getInputProps("color")}
        />
      </SimpleGrid>
      {onTimetable !== undefined && (
        <Checkbox
          {...form.getInputProps("onTimetable", { type: "checkbox" })}
          checked={onTimetable}
          label={t(
            timetable?.kind === "lms"
              ? "courses.showLmsTimetable"
              : "courses.showOnTheTimetable",
          )}
        />
      )}
      <Fieldset legend={t("courses.meetings")} disabled={!owned}>
        <Stack gap="space4">
          {rows.map((row, index) => (
            <Paper
              withBorder
              p="space5"
              key={index}
              onChange={() => form.clearFieldError(`meetings.${index}`)}
            >
              <Stack gap="space4">
                <DayChips
                  disabled={!owned}
                  {...form.getInputProps(`meetings.${index}.days`)}
                  value={row.days}
                />
                <Group gap="space4" wrap="nowrap">
                  <Select
                    flex={3}
                    aria-label={t("courses.period")}
                    data-path={`meetings.${index}.slot`}
                    value={row.slot}
                    onChange={(value) => {
                      if (value === null) return;
                      form.clearFieldError(`meetings.${index}`);
                      const slot = classSlots.find((s) => s.label === value);
                      form.replaceListItem("meetings", index, {
                        ...row,
                        slot: value,
                        periods: slot
                          ? [...slot.periods]
                          : value === "custom"
                            ? []
                            : row.periods,
                        startTime: slot?.start ?? row.startTime,
                        endTime: slot?.end ?? row.endTime,
                      });
                    }}
                    data={[
                      ...classSlots.map((slot) => ({
                        value: slot.label,
                        label: `${slot.label} · ${slot.start}–${slot.end}`,
                      })),
                      ...(row.periods.length > 0 &&
                      !classSlots.some((slot) => slot.label === row.slot)
                        ? [
                            {
                              value: row.slot,
                              label: `${row.periods[0]}-${row.periods.at(-1)} · ${row.startTime}–${row.endTime}`,
                            },
                          ]
                        : []),
                      { value: "custom", label: t("courses.customTime") },
                    ]}
                  />
                  <TextInput
                    flex={2}
                    aria-label={t("common.room")}
                    placeholder={t("common.room")}
                    {...form.getInputProps(`meetings.${index}.room`)}
                  />
                  <CloseButton
                    aria-label={t("courses.removeMeeting")}
                    onClick={() => form.removeListItem("meetings", index)}
                  />
                </Group>
                {row.slot === "custom" && (
                  <Group grow gap="space4">
                    <TextInput
                      type="time"
                      aria-label={t("courses.starts")}
                      {...form.getInputProps(`meetings.${index}.startTime`)}
                    />
                    <TextInput
                      type="time"
                      aria-label={t("courses.ends")}
                      {...form.getInputProps(`meetings.${index}.endTime`)}
                    />
                  </Group>
                )}
                {form.errors[`meetings.${index}`] && (
                  <Input.Error role="alert">
                    {form.errors[`meetings.${index}`]}
                  </Input.Error>
                )}
              </Stack>
            </Paper>
          ))}
          {!rows.length && (
            <EmptyState
              size="sm"
              icon={<CalendarPlus />}
              description={t("courses.noMeetingsAddOneAbove")}
            />
          )}
          <Button
            variant="light"
            w="fit-content"
            onClick={() =>
              form.insertListItem("meetings", blankRow(classSlots))
            }
          >
            {t("courses.add")}
          </Button>
        </Stack>
      </Fieldset>
    </EditorDrawer>
  );
}

export type EventDraft = Pick<
  PersonalEvent,
  "title" | "room" | "days" | "startTime" | "endTime" | "color"
>;

/** What the course form says for each problem Core finds (`MeetingProblem`). */
const MEETING_PROBLEMS: Record<MeetingProblem, MessageKey> = {
  times: "courses.aMeetingMustEndAfter",
  periods: "courses.aMeetingsPeriodsMustRun",
};
/** The field of the meeting's row that puts it right. */
const MEETING_FIELD: Record<MeetingProblem, keyof MeetingRow> = {
  times: "endTime",
  periods: "slot",
};

/** What the form says for each problem Core finds (`EventProblem`). */
const EVENT_PROBLEMS: Record<EventProblem, MessageKey> = {
  title: "courses.eventNeedsATitle",
  days: "courses.pickAtLeastOneWeekday",
  order: "courses.theEventMustEndAfter",
  color: "courses.eventColorIsInvalid",
};
/** Where the form says it: the order is a rule over two fields. */
const EVENT_FIELD: Record<EventProblem, keyof EventDraft | "root"> = {
  title: "title",
  days: "days",
  order: "root",
  color: "color",
};

export function EventEditor({
  event,
  defaults,
  term,
  onClose,
  onSave,
  onDelete,
}: {
  event?: PersonalEvent;
  /** A new event's day and times (Core's `NewEventDraft`). */
  defaults?: Pick<NewEventDraft, "days" | "startTime" | "endTime">;
  term: TermId;
  onClose: () => void;
  onSave: (draft: EventDraft) => Promise<unknown> | void;
  onDelete?: () => Promise<unknown> | void;
}) {
  const form = useForm<EventDraft>({
    initialValues: {
      title: event?.title ?? "",
      room: event?.room ?? "",
      days: event?.days ?? defaults?.days ?? [],
      startTime: event?.startTime ?? defaults?.startTime ?? "",
      endTime: event?.endTime ?? defaults?.endTime ?? "",
      color: event?.color,
    },
    // Core refuses each of these empty too.
    validate: {
      title: isNotEmpty(t("courses.eventNeedsATitle")),
      days: isNotEmpty(t("courses.pickAtLeastOneWeekday")),
      startTime: isNotEmpty(t("forms.required")),
      endTime: isNotEmpty(t("forms.required")),
    },
  });
  const run = useFormGuard(form);
  const submit = form.onSubmit((draft, event) => {
    const element = event?.currentTarget;
    return run(async () => {
      // Core judges the form as saving would (`EventCheck`); saving checks
      // again, so a form Core has not answered for still saves.
      const check = await scheduleQuery({
        kind: "eventCheck",
        title: draft.title,
        days: draft.days,
        startTime: draft.startTime,
        endTime: draft.endTime,
        color: draft.color,
      });
      if (check?.problem) {
        const field = EVENT_FIELD[check.problem];
        form.setFieldError(field, t(EVENT_PROBLEMS[check.problem]));
        focusField(element, field);
        return;
      }
      await onSave({
        ...draft,
        title: draft.title.trim(),
        room: draft.room.trim(),
      });
    });
  }, focusFirstError);
  return (
    <EditorDrawer
      title={t(event ? "courses.editWeeklyEvent" : "courses.newWeeklyEvent")}
      subtitle={term.replace("-", " ")}
      width={440}
      busy={form.submitting}
      error={form.errors.root}
      run={run}
      onClose={onClose}
      onSubmit={submit}
      danger={
        event &&
        onDelete && {
          label: t("courses.deleteEvent"),
          hint: t("courses.removeThisEventFromYour"),
          question: t("courses.deleteTitle", { title: event.title }),
          confirm: t("common.delete"),
          run: onDelete,
        }
      }
    >
      <TextInput
        data-autofocus
        required
        label={t("courses.title")}
        {...form.getInputProps("title")}
      />
      <TextInput label={t("common.room")} {...form.getInputProps("room")} />
      <Input.Wrapper
        labelElement="div"
        label={t("courses.everyWeekOn")}
        error={form.errors.days}
      >
        <DayChips {...form.getInputProps("days")} value={form.values.days} />
      </Input.Wrapper>
      {/* A new event without a choice gets its colour from Core. */}
      <ColorInput
        label={t("courses.color")}
        aria-label={t("courses.customColor")}
        swatches={[...palette]}
        {...form.getInputProps("color")}
        value={form.values.color ?? palette[0]}
      />
      <SimpleGrid cols={2} spacing="space6">
        <TextInput
          type="time"
          required
          label={t("courses.starts")}
          {...form.getInputProps("startTime")}
        />
        <TextInput
          type="time"
          required
          label={t("courses.ends")}
          {...form.getInputProps("endTime")}
        />
      </SimpleGrid>
    </EditorDrawer>
  );
}

export function TermDialog({
  existing,
  defaultYear,
  onClose,
  onAdd,
}: {
  existing: TermId[];
  defaultYear: number;
  onClose: () => void;
  onAdd: (term: TermId) => void;
}) {
  const form = useForm({
    initialValues: { year: String(defaultYear), quarter: "1Q" },
  });
  const term = `${form.values.year}-${form.values.quarter}` as TermId;
  const taken = existing.includes(term);
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("courses.addQuarter")}
      size="sm"
      centered
    >
      <form
        onSubmit={form.onSubmit(() => {
          if (!taken) onAdd(term);
        })}
      >
        <Stack>
          <Group gap="space4" wrap="nowrap">
            <Select
              flex={1}
              aria-label={t("common.academicYear")}
              {...form.getInputProps("year")}
              data={Array.from({ length: 7 }, (_, i) =>
                String(defaultYear - 3 + i),
              )}
            />
            <SegmentedControl
              data={["1Q", "2Q", "3Q", "4Q"]}
              {...form.getInputProps("quarter")}
            />
          </Group>
          <FormActions
            error={taken && t("courses.thisQuarterAlreadyExists")}
            onCancel={onClose}
            submit={t("courses.addTerm", { term: term.replace("-", " ") })}
            submitProps={{ disabled: taken }}
          />
        </Stack>
      </form>
    </Modal>
  );
}
