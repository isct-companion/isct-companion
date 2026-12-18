import type { ReactNode } from "react";
import { CalendarPlus } from "lucide-react";
import {
  COURSE_PALETTE,
  type CourseCheck,
  type EventCheck,
  type EventProblem,
  type MeetingProblem,
  type NewEventDraft,
} from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { scheduleQuery } from "../../platform/core-query";
import { UiButton, UiInput, UiSelect, EmptyState } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import {
  DeadlineCourseField,
  type DeadlineCourseChoice,
} from "../../components/assignments/DeadlineCourseSearch";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { useState, type FormEvent } from "react";
import type {
  Assignment,
  Course,
  InstructionLanguage,
  Meeting,
  PersonalEvent,
  TermId,
} from "../../lib/model";
import { jstClock, tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
import {
  classSlots as teachingClassSlots,
  type ClassSlot,
} from "../../lib/timetable-layout";
import type {
  CourseTimetableControl,
  DeadlineCourse,
  TeachingPeriod,
} from "../../generated/persistence";
import { dayNames, dayShort } from "../../components/timetable/timetable";
import {
  Checkbox,
  Chip,
  Drawer,
  Group,
  Modal,
  SegmentedControl,
  Text,
} from "../../components/ui";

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
          <Text c="dimmed" size="xs">
            {subtitle}
          </Text>
        </div>
      }
      overlayProps={{ backgroundOpacity: 0.28, blur: 1 }}
      styles={{ body: { height: "calc(100% - 64px)", padding: 0 } }}
    >
      <form
        className={narrow ? "sheetInner narrow" : "sheetInner"}
        onSubmit={onSubmit}
        aria-busy={busy}
      >
        {children}
        {/* Cancel and Save close the form at its bottom right, as in every
            other dialog; the form scrolls above them. */}
        <Group className="sheetActions" justify="flex-end" py="space-5">
          <UiButton
            type="button"
            className="button"
            disabled={busy}
            onClick={onClose}
          >
            {t("common.cancel")}
          </UiButton>
          <UiButton type="submit" className="button primary" disabled={busy}>
            {t("common.save")}
          </UiButton>
        </Group>
        {danger}
      </form>
    </Drawer>
  );
}

/** An editor's delete footer: what deleting does, and a button that asks
 * first. */
function DangerZone({
  title,
  detail,
  confirm,
  action,
  busy,
  onConfirm,
}: {
  title: string;
  detail?: string;
  confirm: string;
  action: string;
  busy: boolean;
  onConfirm: () => void;
}) {
  return (
    <footer className="sheetDangerZone">
      <div>
        <b>{title}</b>
        {detail && <span>{detail}</span>}
      </div>
      <UiButton
        type="button"
        className="button danger"
        disabled={busy}
        onClick={async () => {
          if (await confirmAction(confirm, action)) onConfirm();
        }}
      >
        {action}
      </UiButton>
    </footer>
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
        ? await scheduleQuery<CourseCheck | null>({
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
          <DangerZone
            title={t(
              deletingPlan ? "courses.removeCoursePlan" : "courses.deleteCourse",
            )}
            detail={
              deletingPlan ? undefined : t("courses.removeThisLocalCourseAnd")
            }
            confirm={t(
              deletingPlan
                ? "courses.removeCoursePlanTitle"
                : "courses.deleteTitleThisCannotBe",
              { title: course.title },
            )}
            action={t(deletingPlan ? "common.remove" : "common.delete")}
            busy={submission.busy}
            onConfirm={() => void submission.run(onDelete)}
          />
        )
      }
    >
      <div className="sheetBody courseEditBody">
        <section className="sheetCol">
          <label className="field wide">
            <span>{t("courses.title")}</span>
            <UiInput
              autoFocus
              required
              value={values.title}
              onChange={(e) => setValues({ ...values, title: e.target.value })}
              placeholder={t("courses.titleExample")}
            />
          </label>
          <label className="field">
            <span>{t("courses.code")}</span>
            <UiInput
              required
              disabled={!owned}
              value={values.code}
              onChange={(e) => setValues({ ...values, code: e.target.value })}
              placeholder="CSC.T354"
            />
          </label>
          <label className="field">
            <span>{t("courses.credits")}</span>
            <UiInput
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
          <label className="field wide">
            <span>{t("courses.instructor")}</span>
            <UiInput
              value={values.instructor}
              onChange={(e) =>
                setValues({ ...values, instructor: e.target.value })
              }
            />
          </label>
          <label className="field">
            <span>{t("common.language")}</span>
            <UiSelect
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
          <div className="field">
            <span>{t("courses.color")}</span>
            <div className="swatches">
              {palette.map((color) => (
                <UiButton
                  type="button"
                  key={color}
                  className={values.color === color ? "on" : ""}
                  style={{ background: color }}
                  aria-label={color}
                  onClick={() => setValues({ ...values, color })}
                />
              ))}
              <UiInput
                type="color"
                value={values.color}
                aria-label={t("courses.customColor")}
                onChange={(e) =>
                  setValues({ ...values, color: e.target.value })
                }
              />
            </div>
          </div>
          {onTimetable !== undefined && (
            <Checkbox
              className="wide"
              checked={onTimetable}
              label={t(
                timetable?.kind === "lms"
                  ? "courses.showLmsTimetable"
                  : "courses.showOnTheTimetable",
              )}
              onCheckedChange={(checked) =>
                setTimetableChoice(checked === true)
              }
            />
          )}
        </section>
        <fieldset className="sheetCol" disabled={!owned}>
          <div className="sheetColHead">
            <b>{t("courses.meetings")}</b>
            <UiButton
              type="button"
              className="button small"
              onClick={() => setRows([...rows, blankRow(classSlots)])}
            >
              {t("courses.add")}
            </UiButton>
          </div>
          <div className="meetingRows">
            {rows.map((row, index) => (
              <div className="meetingRow" key={index}>
                <DayChips
                  value={row.days}
                  onChange={(days) => setRow(index, { days })}
                />
                <UiSelect
                  aria-label={t("courses.period")}
                  value={row.slot}
                  onChange={(value) => {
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
                  <div className="timeRange">
                    <UiInput
                      type="time"
                      aria-label={t("courses.starts")}
                      value={row.startTime}
                      onChange={(e) =>
                        setRow(index, { startTime: e.target.value })
                      }
                    />
                    <UiInput
                      type="time"
                      aria-label={t("courses.ends")}
                      value={row.endTime}
                      onChange={(e) =>
                        setRow(index, { endTime: e.target.value })
                      }
                    />
                  </div>
                )}
                <UiInput
                  aria-label={t("common.room")}
                  placeholder={t("common.room")}
                  value={row.room}
                  onChange={(e) => setRow(index, { room: e.target.value })}
                />
                <UiButton
                  type="button"
                  className="iconButton"
                  aria-label={t("courses.removeMeeting")}
                  onClick={() => setRows(rows.filter((_, i) => i !== index))}
                >
                  ×
                </UiButton>
              </div>
            ))}
            {!rows.length && (
              <EmptyState compact icon={CalendarPlus}>
                {t("courses.noMeetingsAddOneAbove")}
              </EmptyState>
            )}
          </div>
          {error && (
            <p className="formError" role="alert">
              {error}
            </p>
          )}
          {submission.error && (
            <p className="formError" role="alert">
              {submission.error}
            </p>
          )}
        </fieldset>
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
      const check = await scheduleQuery<EventCheck | null>({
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
          <DangerZone
            title={t("courses.deleteEvent")}
            detail={t("courses.removeThisEventFromYour")}
            confirm={t("courses.deleteTitle", { title: event.title })}
            action={t("common.delete")}
            busy={submission.busy}
            onConfirm={() => void submission.run(onDelete)}
          />
        )
      }
    >
      <div className="sheetBody single">
        <label className="field wide">
          <span>{t("courses.title")}</span>
          <UiInput
            autoFocus
            required
            value={draft.title}
            onChange={(e) => setDraft({ ...draft, title: e.target.value })}
            placeholder={t("courses.titleExampleEvent")}
          />
        </label>
        <label className="field wide">
          <span>{t("common.room")}</span>
          <UiInput
            value={draft.room}
            onChange={(e) => setDraft({ ...draft, room: e.target.value })}
          />
        </label>
        <div className="field wide">
          <span>{t("courses.everyWeekOn")}</span>
          <DayChips
            value={draft.days}
            onChange={(days) => setDraft({ ...draft, days })}
          />
        </div>
        <div className="field wide">
          <span>{t("courses.color")}</span>
          {/* A new event without a choice gets its colour from Core. */}
          <div className="swatches">
            {palette.map((color) => (
              <UiButton
                type="button"
                key={color}
                className={draft.color === color ? "on" : ""}
                style={{ background: color }}
                aria-label={color}
                aria-pressed={draft.color === color}
                onClick={() => setDraft({ ...draft, color })}
              />
            ))}
            <UiInput
              type="color"
              value={draft.color ?? palette[0]}
              aria-label={t("courses.customColor")}
              onChange={(e) => setDraft({ ...draft, color: e.target.value })}
            />
          </div>
        </div>
        <label className="field">
          <span>{t("courses.starts")}</span>
          <UiInput
            type="time"
            required
            value={draft.startTime}
            onChange={(e) => setDraft({ ...draft, startTime: e.target.value })}
          />
        </label>
        <label className="field">
          <span>{t("courses.ends")}</span>
          <UiInput
            type="time"
            required
            value={draft.endTime}
            onChange={(e) => setDraft({ ...draft, endTime: e.target.value })}
          />
        </label>
        {error && (
          <p className="formError wide" role="alert">
            {error}
          </p>
        )}
        {submission.error && (
          <p className="formError wide" role="alert">
            {submission.error}
          </p>
        )}
      </div>
    </EditorDrawer>
  );
}

export type DeadlineDraft = {
  title: string;
  /** RFC 3339 in Japan time, as Core stores it. */
  dueAt: string;
  courseId?: string;
  /** A school-catalog course instead of one of the person's. */
  courseCode?: string;
  courseTitle?: string;
  url?: string;
};

/** A deadline the person adds: due date and time (Japan time), name, an
 * optional course and an optional link. The course list is this quarter's;
 * 其他… searches the person's other courses and the school catalog. Core
 * validates and stores it. */
export function CustomDeadlineEditor({
  assignment,
  courseId,
  courses,
  onClose,
  onSave,
  onDelete,
}: {
  assignment?: Assignment;
  /** The course a new one starts with: the course page's it was added on. */
  courseId?: string;
  courses: readonly DeadlineCourse[];
  onClose: () => void;
  onSave: (draft: DeadlineDraft) => Promise<unknown> | void;
  onDelete?: () => Promise<unknown> | void;
}) {
  const submission = useSubmissionGuard();
  const due = assignment?.dueAt ? new Date(assignment.dueAt) : undefined;
  const [title, setTitle] = useState(assignment?.title ?? "");
  const [date, setDate] = useState(tokyoDate(due ?? new Date(wallNow())));
  const [time, setTime] = useState(due ? jstClock(due) : "23:59");
  const [course, setCourse] = useState<DeadlineCourseChoice | undefined>(() => {
    const own = courses.find(
      (item) => item.courseId === (assignment?.courseId ?? courseId),
    );
    if (own) return { courseId: own.courseId, title: own.title };
    if (assignment?.courseCode)
      return {
        code: assignment.courseCode,
        title: assignment.courseTitle ?? assignment.courseCode,
      };
    return undefined;
  });
  const [url, setUrl] = useState(assignment?.sourceUrl ?? "");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    void submission.run(() =>
      onSave({
        title: title.trim(),
        dueAt: `${date}T${time}:00+09:00`,
        courseId: course?.courseId,
        courseCode: course?.courseId ? undefined : course?.code,
        courseTitle: course?.courseId ? undefined : course?.title,
        url: url.trim() || undefined,
      }),
    );
  };
  return (
    <EditorDrawer
      title={t(
        // With a course it is that course's assignment.
        course
          ? assignment
            ? "assignments.editAssignment"
            : "assignments.newAssignment"
          : assignment
            ? "assignments.editDeadline"
            : "assignments.newDeadline",
      )}
      subtitle={t("assignments.deadlineCourseHint")}
      width={440}
      busy={submission.busy}
      onClose={onClose}
      onSubmit={submit}
      narrow
      danger={
        assignment &&
        onDelete && (
          <DangerZone
            title={t("common.delete")}
            detail={t("assignments.deleteDeadlineDetail")}
            confirm={t("courses.deleteTitle", { title: assignment.title })}
            action={t("common.delete")}
            busy={submission.busy}
            onConfirm={() => void submission.run(onDelete)}
          />
        )
      }
    >
      <div className="sheetBody single">
        <label className="field">
          <span>{t("assignments.dueDate")}</span>
          <UiInput
            type="date"
            required
            value={date}
            onChange={(e) => setDate(e.target.value)}
          />
        </label>
        <label className="field">
          <span>{t("assignments.dueTime")}</span>
          <UiInput
            type="time"
            required
            value={time}
            onChange={(e) => setTime(e.target.value)}
          />
        </label>
        <label className="field wide">
          <span>{t("assignments.deadlineName")}</span>
          <UiInput
            autoFocus
            required
            value={title}
            onChange={(e) => setTitle(e.target.value)}
          />
        </label>
        <DeadlineCourseField
          courses={courses}
          value={course}
          onChange={setCourse}
        />
        <label className="field wide">
          <span>{t("assignments.deadlineLink")}</span>
          {/* Text, not type="url": the form's own check would refuse an
              address typed without https://, which Core completes. */}
          <UiInput
            inputMode="url"
            autoCapitalize="off"
            spellCheck={false}
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://"
          />
        </label>
        {submission.error && (
          <p className="formError wide" role="alert">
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
        className="termForm"
        onSubmit={(e) => {
          e.preventDefault();
          if (!taken) onAdd(term);
        }}
      >
        <div className="modalFields">
          <UiSelect
            aria-label={t("common.academicYear")}
            value={year}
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
        <div className="sheetActions">
          <UiButton type="button" className="button" onClick={onClose}>
            {t("common.cancel")}
          </UiButton>
          <UiButton type="submit" className="button primary" disabled={taken}>
            {t("courses.addTerm", { term: term.replace("-", " ") })}
          </UiButton>
        </div>
      </form>
    </Modal>
  );
}
