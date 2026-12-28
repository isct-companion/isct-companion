import type { ReactNode } from "react";
import { CalendarPlus } from "lucide-react";
import {
  COURSE_PALETTE,
  type EventProblem,
  type MeetingProblem,
  type NewEventDraft,
} from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { scheduleQuery } from "../../platform/core-query";
import {
  ActionIcon,
  Button,
  Checkbox,
  Chip,
  ColorInput,
  EmptyState,
  Group,
  SegmentedControl,
  Select,
  Text,
  TextInput,
  Paper,
} from "@mantine/core";
import { Drawer, Modal } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { useState, type FormEvent } from "react";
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
import { dayNames, dayShort } from "../../components/timetable/timetable";
import styles from "./courses.module.scss";
import clsx from "clsx";
import forms from "../../components/forms.module.scss";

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
  onChange,
}: {
  value: number[];
  onChange: (days: number[]) => void;
}) {
  return (
    <Chip.Group
      multiple
      value={value.map(String)}
      onChange={(days) => onChange(days.map(Number).sort((a, b) => a - b))}
    >
      <Group gap="space-2" role="group" aria-label={t("courses.weekdays")}>
        {dayNames.map((name, index) => (
          <Chip key={name} value={String(index + 1)} size="xs">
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
  onClose,
  onSubmit,
  narrow = false,
  danger,
  children,
}: {
  title: string;
  subtitle: string;
  width: number;
  busy: boolean;
  onClose: () => void;
  onSubmit: (event: FormEvent) => void;
  narrow?: boolean;
  /** Deleting, kept apart under the form's own actions. */
  danger?: ReactNode;
  children: ReactNode;
}) {
  return (
    <Drawer
      opened
      onClose={() => !busy && onClose()}
      closeOnClickOutside={!busy}
      closeOnEscape={!busy}
      position="right"
      size={`min(${width}px, 100%)`}
      title={
        <div>
          <Text fw={700}>{title}</Text>
          <Text c="muted" size="xs">
            {subtitle}
          </Text>
        </div>
      }
      // Cancel stands at the foot; a second × here would lie under the
      // window's own on Windows.
      withCloseButton={false}
      overlayProps={{ backgroundOpacity: 0.28, blur: 1 }}
      styles={{ body: { padding: 0 } }}
    >
      <form
        className={clsx(
          narrow ? [styles.sheetInner, styles.narrow] : styles.sheetInner,
        )}
        onSubmit={onSubmit}
        aria-busy={busy}
      >
        {children}
        {/* Cancel and Save close the form at its bottom right, as in every
            other dialog; the form scrolls above them. */}
        <Group className={styles.sheetActions} justify="flex-end" py="space-5">
          <Button variant="light" disabled={busy} onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" disabled={busy}>
            {t("common.save")}
          </Button>
        </Group>
        {danger}
      </form>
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
  const submission = useSubmissionGuard();
  const classSlots = teachingClassSlots(teachingPeriods);
  const [values, setValues] = useState({
    title: course?.title ?? "",
    code: course?.code ?? "",
    instructor: course?.instructor ?? "",
    credits: course?.credits ?? 2,
    language: course?.instructionLanguage ?? "ja",
    color: course?.color ?? palette[0],
    url: course?.url ?? "",
  });
  const [timetableChoice, setTimetableChoice] = useState<boolean>();
  const onTimetable = timetableChoice ?? timetable?.visible;
  const [rows, setRows] = useState<MeetingRow[]>(() =>
    course?.meetings.length
      ? course.meetings.map((meeting) => rowFromMeeting(meeting, classSlots))
      : [blankRow(classSlots)],
  );
  const [error, setError] = useState("");
  const setRow = (index: number, patch: Partial<MeetingRow>) =>
    setRows((current) =>
      current.map((row, i) => (i === index ? { ...row, ...patch } : row)),
    );
  const submit = (event: FormEvent) => {
    event.preventDefault();
    // A row without weekdays is an unused row of the form, not a meeting.
    const meetings: Meeting[] = rows
      .filter((row) => row.days.length)
      .map((row) => ({
        days: row.days,
        periods: [...row.periods],
        startTime: row.startTime,
        endTime: row.endTime,
        room: row.room.trim(),
      }));
    const timetableChange =
      timetable?.kind === "lms" ? timetableChoice : onTimetable;
    void submission.run(async () => {
      // Core judges the meetings as saving would (`CourseCheck`); saving
      // checks again, so a form Core has not answered for still saves.
      const check = owned
        ? await scheduleQuery({
            kind: "courseCheck",
            meetings,
          })
        : null;
      if (check?.problem) return setError(t(MEETING_PROBLEMS[check.problem]));
      await onSave({ ...values, meetings, onTimetable: timetableChange });
    });
  };
  return (
    <EditorDrawer
      title={t(course ? "courses.editCourse" : "courses.newCourse")}
      subtitle={term.replace("-", " ")}
      width={560}
      busy={submission.busy}
      onClose={onClose}
      onSubmit={submit}
      danger={
        course &&
        onDelete && (
          <footer className={styles.sheetDangerZone}>
            <div>
              <b>
                {t(
                  deletingPlan
                    ? "courses.removeCoursePlan"
                    : "courses.deleteCourse",
                )}
              </b>
              {!deletingPlan && (
                <span>{t("courses.removeThisLocalCourseAnd")}</span>
              )}
            </div>
            <Button
              variant="light"
              color="danger"
              disabled={submission.busy}
              onClick={async () => {
                if (
                  await confirmAction(
                    t(
                      deletingPlan
                        ? "courses.removeCoursePlanTitle"
                        : "courses.deleteTitleThisCannotBe",
                      {
                        title: course.title,
                      },
                    ),
                    t(deletingPlan ? "common.remove" : "common.delete"),
                  )
                )
                  void submission.run(onDelete);
              }}
            >
              {t(deletingPlan ? "common.remove" : "common.delete")}
            </Button>
          </footer>
        )
      }
    >
      <div className={clsx(styles.sheetBody, styles.courseEditBody)}>
        <Paper component="section" withBorder className={styles.sheetCol}>
          <label className={clsx(styles.field, forms.wide)}>
            <span>{t("courses.title")}</span>
            <TextInput
              data-autofocus
              required
              value={values.title}
              onChange={(e) => setValues({ ...values, title: e.target.value })}
            />
          </label>
          <label className={styles.field}>
            <span>{t("courses.code")}</span>
            <TextInput
              required
              disabled={!owned}
              value={values.code}
              onChange={(e) => setValues({ ...values, code: e.target.value })}
            />
          </label>
          <label className={styles.field}>
            <span>{t("courses.credits")}</span>
            <TextInput
              type="number"
              min="0"
              step="0.5"
              disabled={!owned}
              value={values.credits}
              onChange={(e) =>
                setValues({ ...values, credits: Number(e.target.value) })
              }
            />
          </label>
          <label className={clsx(styles.field, forms.wide)}>
            <span>{t("courses.instructor")}</span>
            <TextInput
              value={values.instructor}
              onChange={(e) =>
                setValues({ ...values, instructor: e.target.value })
              }
            />
          </label>
          <label className={styles.field}>
            <span>{t("common.language")}</span>
            <Select
              disabled={!owned}
              value={values.language}
              onChange={(value) =>
                setValues({
                  ...values,
                  language: value as InstructionLanguage,
                })
              }
              data={[
                { value: "ja", label: t("courses.japanese") },
                { value: "en", label: t("courses.english") },
                { value: "ja-en", label: t("courses.japaneseEnglish") },
                { value: "other", label: t("courses.other") },
              ]}
            />
          </label>
          <div className={styles.field}>
            <span>{t("courses.color")}</span>
            <ColorInput
              aria-label={t("courses.customColor")}
              value={values.color}
              swatches={[...palette]}
              onChange={(color) => setValues({ ...values, color })}
            />
          </div>
          {onTimetable !== undefined && (
            <Checkbox
              className={forms.wide}
              checked={onTimetable}
              label={t(
                timetable?.kind === "lms"
                  ? "courses.showLmsTimetable"
                  : "courses.showOnTheTimetable",
              )}
              onChange={({ currentTarget: { checked } }) =>
                setTimetableChoice(checked)
              }
            />
          )}
        </Paper>
        <Paper
          component="fieldset"
          withBorder
          className={styles.sheetCol}
          disabled={!owned}
        >
          <div className={styles.sheetColHead}>
            <b>{t("courses.meetings")}</b>
            <Button
              variant="light"
              onClick={() => setRows([...rows, blankRow(classSlots)])}
            >
              {t("courses.add")}
            </Button>
          </div>
          <div className={styles.meetingRows}>
            {rows.map((row, index) => (
              <Paper withBorder className={styles.meetingRow} key={index}>
                <DayChips
                  value={row.days}
                  onChange={(days) => setRow(index, { days })}
                />
                <Select
                  aria-label={t("courses.period")}
                  value={row.slot}
                  onChange={(value) => {
                    if (value === null) return;
                    const slot = classSlots.find((s) => s.label === value);
                    setRow(index, {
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
                {row.slot === "custom" && (
                  <div className={styles.timeRange}>
                    <TextInput
                      type="time"
                      aria-label={t("courses.starts")}
                      value={row.startTime}
                      onChange={(e) =>
                        setRow(index, { startTime: e.target.value })
                      }
                    />
                    <TextInput
                      type="time"
                      aria-label={t("courses.ends")}
                      value={row.endTime}
                      onChange={(e) =>
                        setRow(index, { endTime: e.target.value })
                      }
                    />
                  </div>
                )}
                <TextInput
                  aria-label={t("common.room")}
                  placeholder={t("common.room")}
                  value={row.room}
                  onChange={(e) => setRow(index, { room: e.target.value })}
                />
                <ActionIcon
                  aria-label={t("courses.removeMeeting")}
                  onClick={() => setRows(rows.filter((_, i) => i !== index))}
                >
                  ×
                </ActionIcon>
              </Paper>
            ))}
            {!rows.length && (
              <EmptyState
                size="sm"
                icon={<CalendarPlus />}
                description={t("courses.noMeetingsAddOneAbove")}
              />
            )}
          </div>
          {error && (
            <p className={forms.formError} role="alert">
              {error}
            </p>
          )}
          {submission.error && (
            <p className={forms.formError} role="alert">
              {submission.error}
            </p>
          )}
        </Paper>
      </div>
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

/** What the form says for each problem Core finds (`EventProblem`). */
const EVENT_PROBLEMS: Record<EventProblem, MessageKey> = {
  title: "courses.eventNeedsATitle",
  days: "courses.pickAtLeastOneWeekday",
  order: "courses.theEventMustEndAfter",
  color: "courses.eventColorIsInvalid",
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
  const submission = useSubmissionGuard();
  const [draft, setDraft] = useState<EventDraft>({
    title: event?.title ?? "",
    room: event?.room ?? "",
    days: event?.days ?? defaults?.days ?? [],
    startTime: event?.startTime ?? defaults?.startTime ?? "",
    endTime: event?.endTime ?? defaults?.endTime ?? "",
    color: event?.color,
  });
  const [error, setError] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    void submission.run(async () => {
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
      if (check?.problem) return setError(t(EVENT_PROBLEMS[check.problem]));
      await onSave({
        ...draft,
        title: draft.title.trim(),
        room: draft.room.trim(),
      });
    });
  };
  return (
    <EditorDrawer
      title={t(event ? "courses.editWeeklyEvent" : "courses.newWeeklyEvent")}
      subtitle={term.replace("-", " ")}
      width={440}
      busy={submission.busy}
      onClose={onClose}
      onSubmit={submit}
      narrow
      danger={
        event &&
        onDelete && (
          <footer className={styles.sheetDangerZone}>
            <div>
              <b>{t("courses.deleteEvent")}</b>
              <span>{t("courses.removeThisEventFromYour")}</span>
            </div>
            <Button
              variant="light"
              color="danger"
              disabled={submission.busy}
              onClick={async () => {
                if (
                  await confirmAction(
                    t("courses.deleteTitle", { title: event.title }),
                    t("common.delete"),
                  )
                )
                  void submission.run(onDelete);
              }}
            >
              {t("common.delete")}
            </Button>
          </footer>
        )
      }
    >
      <div className={clsx(styles.sheetBody, styles.single)}>
        <label className={clsx(styles.field, forms.wide)}>
          <span>{t("courses.title")}</span>
          <TextInput
            data-autofocus
            required
            value={draft.title}
            onChange={(e) => setDraft({ ...draft, title: e.target.value })}
          />
        </label>
        <label className={clsx(styles.field, forms.wide)}>
          <span>{t("common.room")}</span>
          <TextInput
            value={draft.room}
            onChange={(e) => setDraft({ ...draft, room: e.target.value })}
          />
        </label>
        <div className={clsx(styles.field, forms.wide)}>
          <span>{t("courses.everyWeekOn")}</span>
          <DayChips
            value={draft.days}
            onChange={(days) => setDraft({ ...draft, days })}
          />
        </div>
        <div className={clsx(styles.field, forms.wide)}>
          <span>{t("courses.color")}</span>
          {/* A new event without a choice gets its colour from Core. */}
          <ColorInput
            aria-label={t("courses.customColor")}
            value={draft.color ?? palette[0]}
            swatches={[...palette]}
            onChange={(color) => setDraft({ ...draft, color })}
          />
        </div>
        <label className={styles.field}>
          <span>{t("courses.starts")}</span>
          <TextInput
            type="time"
            required
            value={draft.startTime}
            onChange={(e) => setDraft({ ...draft, startTime: e.target.value })}
          />
        </label>
        <label className={styles.field}>
          <span>{t("courses.ends")}</span>
          <TextInput
            type="time"
            required
            value={draft.endTime}
            onChange={(e) => setDraft({ ...draft, endTime: e.target.value })}
          />
        </label>
        {error && (
          <p className={clsx(forms.formError, forms.wide)} role="alert">
            {error}
          </p>
        )}
        {submission.error && (
          <p className={clsx(forms.formError, forms.wide)} role="alert">
            {submission.error}
          </p>
        )}
      </div>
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
  const [year, setYear] = useState(defaultYear);
  const [quarter, setQuarter] = useState<"1Q" | "2Q" | "3Q" | "4Q">("1Q");
  const term = `${year}-${quarter}` as TermId;
  const taken = existing.includes(term);
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("courses.addQuarter")}
      size="sm"
      centered
      overlayProps={{ backgroundOpacity: 0.28, blur: 1 }}
    >
      <form
        className={styles.termForm}
        onSubmit={(e) => {
          e.preventDefault();
          if (!taken) onAdd(term);
        }}
      >
        <div className={styles.modalFields}>
          <Select
            aria-label={t("common.academicYear")}
            value={String(year)}
            onChange={(value) => setYear(Number(value))}
            data={Array.from({ length: 7 }, (_, i) =>
              String(defaultYear - 3 + i),
            )}
          />
          <SegmentedControl
            value={quarter}
            data={["1Q", "2Q", "3Q", "4Q"]}
            onChange={(value) => setQuarter(value as typeof quarter)}
          />
        </div>
        <small>{taken ? t("courses.thisQuarterAlreadyExists") : " "}</small>
        <div className={styles.sheetActions}>
          <Button variant="light" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" disabled={taken}>
            {t("courses.addTerm", { term: term.replace("-", " ") })}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
