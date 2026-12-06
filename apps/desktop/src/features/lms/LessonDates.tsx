import { useState } from "react";
import {
  Button,
  EmptyState,
  Modal,
  UiButton,
  UiInput,
  cx,
} from "../../components/ui";
import { CalendarDays, Redo2, Undo2, X } from "lucide-react";
import type {
  ClassDayDraft,
  ClassDaysView,
  ClassLesson,
  ClassStatus,
  CourseContent,
} from "../../generated/persistence";
import { useScheduleQuery } from "../../platform/core-query";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { formatJst, tokyoDate } from "../../lib/civil-date";
import { wallNow } from "../../platform/use-clock";
import { t } from "../../i18n";

/** Sends a lesson change; the page confirms it with `message` and an Undo
 * that sends `undo`. */
export type EditLessons = (
  intent: WorkspaceIntent,
  message: string,
  undo: WorkspaceIntent,
) => void;

/** A rail label as the desktop words it: a bare number in the UI language,
 * another series (演習 3) as Core labels it. */
export const lessonName = (label: string) =>
  /^\d+$/.test(label) ? t("lms.lessonNumber", { number: label }) : label;

/** A class's day as the lists and messages name it: 2026/10/05 (Mon). */
const classDay = (occurrence: string, locale: string) =>
  formatJst(occurrence, locale, { date: true, weekday: "short" });

/** A date (`YYYY-MM-DD`) as a class day. */
const dateDay = (date: string, locale: string) =>
  classDay(`${date}T00:00:00+09:00`, locale);

const takesPlace = (status: ClassStatus) =>
  status === "class" || status === "added";

/** The class-day and lesson changes Core offers for one course, each
 * confirmed with Undo (slotledger `3eb157`). */
export function lessonEdits(
  courseId: string,
  content: CourseContent,
  locale: string,
  edit: EditLessons,
) {
  // A lesson change is undone by the marks Core read before it.
  const undoMarks: WorkspaceIntent = {
    kind: "setLessonMarks",
    courseId,
    marks: content.marks,
  };
  const set = (occurrence: string, sectionId: number, label: string) => {
    // The shortcut's class says whether it is today's or the next one.
    const today = occurrence.startsWith(tokyoDate(new Date(wallNow())));
    const shortcut = occurrence === content.classAt;
    const lesson = lessonName(label);
    edit(
      { kind: "recordLesson", courseId, occurrence, sectionId },
      shortcut && today
        ? t("app.todaysTimeClassIsRecorded", {
            time: formatJst(occurrence, locale, { time: true }),
            lesson,
          })
        : shortcut
          ? t("app.yourNextClassDateIs", {
              date: formatJst(occurrence, locale, {
                date: true,
                weekday: "short",
                time: true,
              }),
              lesson,
            })
          : t("lessonDates.classSetTo", {
              date: classDay(occurrence, locale),
              lesson,
            }),
      undoMarks,
    );
  };
  return {
    set,
    reset: (occurrence: string) =>
      edit(
        { kind: "removeLessonMark", courseId, occurrence },
        t("lessonDates.markRemoved", { date: classDay(occurrence, locale) }),
        undoMarks,
      ),
    /** Saves the class-days draft at once; Undo saves its inverse. */
    saveDays: (draft: ClassDayDraft) =>
      edit(
        { kind: "editClassDays", courseId, draft },
        t("lessonDates.saved"),
        { kind: "editClassDays", courseId, draft: inverseDraft(draft) },
      ),
  };
}

type Lesson = { id: number; label: string };
type Edits = ReturnType<typeof lessonEdits>;

/** What a class day's tag says, when it does not simply take place. */
function statusText(day: ClassLesson) {
  switch (day.status) {
    case "added":
      return t("lessonDates.added");
    case "cancelled":
      return t("lessonDates.cancelled");
    case "closed":
      return day.closed ?? t("lessonDates.closed");
    default:
      return "";
  }
}

const EMPTY_DRAFT: ClassDayDraft = { cancel: [], hold: [], add: [], remove: [] };

/** Core's `ClassDayDraft::inverse`: what puts back what a draft changed. */
const inverseDraft = (draft: ClassDayDraft): ClassDayDraft => ({
  cancel: draft.hold,
  hold: draft.cancel,
  add: draft.remove,
  remove: draft.add,
});

const isEmptyDraft = (draft: ClassDayDraft) =>
  !draft.cancel.length &&
  !draft.hold.length &&
  !draft.add.length &&
  !draft.remove.length;

const without = (list: string[], drop: string[]) =>
  list.filter((item) => !drop.includes(item));

/** The draft once `day` is switched: a day that takes place is cancelled,
 * any other held; switching it back to how it was saved drops the change. */
function toggled(
  draft: ClassDayDraft,
  day: ClassLesson,
  saved: ClassDaysView | undefined,
): ClassDayDraft {
  const cancel = without(draft.cancel, day.keys);
  const hold = without(draft.hold, day.keys);
  const before = saved?.classes.find((c) => c.occurrence === day.occurrence);
  const ranBefore = before ? takesPlace(before.status) : true;
  const runs = !takesPlace(day.status);
  if (runs === ranBefore) return { ...draft, cancel, hold };
  return runs
    ? { ...draft, cancel, hold: [...hold, ...day.keys] }
    : { ...draft, cancel: [...cancel, ...day.keys], hold };
}

/** The draft with an added day taken away again. */
function removed(draft: ClassDayDraft, day: ClassLesson): ClassDayDraft {
  const rest = {
    ...draft,
    cancel: without(draft.cancel, day.keys),
    hold: without(draft.hold, day.keys),
  };
  return draft.add.includes(day.date)
    ? { ...rest, add: without(draft.add, [day.date]) }
    : { ...rest, remove: [...draft.remove, day.date] };
}

function added(draft: ClassDayDraft, date: string): ClassDayDraft {
  return draft.remove.includes(date)
    ? { ...draft, remove: without(draft.remove, [date]) }
    : { ...draft, add: [...draft.add, date] };
}

/** The course's class days as chips (slotledger `3eb157`): click one to
 * cancel it or hold it again, add a day (or Quick add the next one), undo or
 * redo a step, and Save writes it all at once. Core previews the draft, so
 * the lessons follow the days that take place before anything is saved. */
export function LessonDatesDialog({
  opened,
  onClose,
  courseId,
  now,
  edits,
  locale,
}: {
  opened: boolean;
  onClose: () => void;
  courseId: string;
  now: string;
  edits: Edits;
  locale: string;
}) {
  const [draft, setDraft] = useState(EMPTY_DRAFT);
  const [undo, setUndo] = useState<ClassDayDraft | null>(null);
  const [redo, setRedo] = useState<ClassDayDraft | null>(null);
  const [date, setDate] = useState("");
  const saved = useScheduleQuery<ClassDaysView | null>(
    { kind: "classDays", courseId, now, draft: EMPTY_DRAFT },
    opened,
  ).value;
  const view =
    useScheduleQuery<ClassDaysView | null>(
      { kind: "classDays", courseId, now, draft },
      opened,
    ).value ?? saved;
  const change = (next: ClassDayDraft) => {
    setUndo(draft);
    setRedo(null);
    setDraft(next);
  };
  const close = () => {
    setDraft(EMPTY_DRAFT);
    setUndo(null);
    setRedo(null);
    setDate("");
    onClose();
  };
  const classes = view?.classes ?? [];
  const taken = new Set(classes.map((day) => day.date));
  const savedStatus = new Map(
    (saved?.classes ?? []).map((day) => [day.occurrence, day.status]),
  );
  const tooMany = view?.lessons != null && view.held > view.lessons;
  return (
    <Modal opened={opened} onClose={close} title={t("lessonDates.title")}>
      <p className="lessonDatesIntro">{t("lessonDates.intro")}</p>
      {view && classes.length === 0 ? (
        <EmptyState icon={CalendarDays} compact>
          {t("lessonDates.empty")}
        </EmptyState>
      ) : (
        <ul className="classDayChips">
          {classes.map((day) => {
            const runs = takesPlace(day.status);
            const edited = savedStatus.get(day.occurrence) !== day.status;
            return (
              <li
                key={day.occurrence}
                className={cx(
                  "classDayChip",
                  !runs && "off",
                  day.status === "added" && "added",
                  edited && "edited",
                )}
              >
                <UiButton
                  type="button"
                  className="classDayChipMain"
                  aria-pressed={runs}
                  title={t(
                    runs ? "lessonDates.markCancelled" : "lessonDates.markHeld",
                  )}
                  onClick={() => change(toggled(draft, day, saved ?? undefined))}
                >
                  <span className="classDayChipDate">
                    {formatJst(day.occurrence, locale, {
                      date: true,
                      weekday: "short",
                    })}
                  </span>
                  <span className="classDayChipLesson">
                    {day.label ? lessonName(day.label) : statusText(day)}
                  </span>
                </UiButton>
                {day.status === "added" && (
                  <UiButton
                    type="button"
                    className="classDayChipRemove"
                    aria-label={t("lessonDates.removeDate", {
                      date: dateDay(day.date, locale),
                    })}
                    onClick={() => change(removed(draft, day))}
                  >
                    <X size={12} aria-hidden />
                  </UiButton>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {tooMany && (
        <p className="lessonDatesWarning" role="status">
          {t("lessonDates.tooMany", { held: view.held, lessons: view.lessons })}
        </p>
      )}
      <div className="lessonDatesAdd">
        <UiInput
          type="date"
          aria-label={t("lessonDates.addDate")}
          min={view?.classFrom ?? undefined}
          max={view?.classTo ?? undefined}
          value={date}
          onChange={(event) => setDate(event.target.value)}
        />
        <Button
          variant="subtle"
          disabled={!date || taken.has(date)}
          onClick={() => {
            change(added(draft, date));
            setDate("");
          }}
        >
          {t("lessonDates.addDate")}
        </Button>
        {view?.quickAdd && (
          <Button
            variant="subtle"
            onClick={() => change(added(draft, view.quickAdd!))}
          >
            {t("lessonDates.quickAdd", {
              date: dateDay(view.quickAdd, locale),
            })}
          </Button>
        )}
      </div>
      <div className="lessonDatesActions">
        <UiButton
          type="button"
          className="lessonDatesStep"
          aria-label={t("common.undo")}
          disabled={!undo}
          onClick={() => {
            if (!undo) return;
            setRedo(draft);
            setDraft(undo);
            setUndo(null);
          }}
        >
          <Undo2 size={16} aria-hidden />
        </UiButton>
        <UiButton
          type="button"
          className="lessonDatesStep"
          aria-label={t("lessonDates.redo")}
          disabled={!redo}
          onClick={() => {
            if (!redo) return;
            setUndo(draft);
            setDraft(redo);
            setRedo(null);
          }}
        >
          <Redo2 size={16} aria-hidden />
        </UiButton>
        <span className="lessonDatesSpacer" />
        <Button variant="subtle" onClick={close}>
          {t("common.cancel")}
        </Button>
        <Button
          disabled={isEmptyDraft(draft)}
          onClick={() => {
            edits.saveDays(draft);
            close();
          }}
        >
          {t("common.save")}
        </Button>
      </div>
    </Modal>
  );
}

/** Which class a lesson was: the course's classes that take place only, so
 * a day without its class cannot be chosen. */
export function ClassDatePicker({
  lesson,
  onClose,
  classes,
  edits,
  locale,
}: {
  lesson: Lesson | null;
  onClose: () => void;
  classes: ClassLesson[];
  edits: Edits;
  locale: string;
}) {
  const held = classes.filter((day) => takesPlace(day.status));
  return (
    <Modal
      opened={lesson != null}
      onClose={onClose}
      title={
        lesson &&
        t("lessonDates.pickClass", { lesson: lessonName(lesson.label) })
      }
    >
      {held.length === 0 ? (
        <EmptyState icon={CalendarDays} compact>
          {t("lessonDates.empty")}
        </EmptyState>
      ) : (
        <ol className="lessonDates picking">
          {held.map((item) => (
            <li key={item.occurrence} className={cx(item.held && "held")}>
              <UiButton
                type="button"
                className="lessonDatesPick"
                onClick={() => {
                  if (!lesson) return;
                  edits.set(item.occurrence, lesson.id, lesson.label);
                  onClose();
                }}
              >
                <span className="lessonDatesWhen">
                  {classDay(item.occurrence, locale)}
                  <small>
                    {item.startTime}–{item.endTime}
                  </small>
                </span>
                <span className="lessonDatesSource">
                  {item.label ? lessonName(item.label) : ""}
                </span>
              </UiButton>
            </li>
          ))}
        </ol>
      )}
    </Modal>
  );
}
