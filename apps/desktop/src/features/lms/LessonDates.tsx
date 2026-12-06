import { useState } from "react";
import {
  Button,
  EmptyState,
  Modal,
  UiButton,
  UiInput,
  cx,
} from "../../components/ui";
import { CalendarDays, X } from "lucide-react";
import type {
  ClassLesson,
  ClassStatus,
  CourseContent,
} from "../../generated/persistence";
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
  const cancelled = (day: ClassLesson, cancelled: boolean) =>
    ({ kind: "setClassCancelled", keys: day.keys, cancelled }) as const;
  const added = (date: string) =>
    ({ kind: "addClassDate", courseId, date }) as const;
  const removed = (date: string) =>
    ({ kind: "removeClassDate", courseId, date }) as const;
  return {
    set,
    reset: (occurrence: string) =>
      edit(
        { kind: "removeLessonMark", courseId, occurrence },
        t("lessonDates.markRemoved", { date: classDay(occurrence, locale) }),
        undoMarks,
      ),
    /** A class day that takes place is cancelled; any other is held. */
    toggle: (day: ClassLesson) => {
      const cancel = takesPlace(day.status);
      edit(
        cancelled(day, cancel),
        t(cancel ? "lessonDates.cancelledOn" : "lessonDates.heldOn", {
          date: classDay(day.occurrence, locale),
        }),
        cancelled(day, !cancel),
      );
    },
    add: (date: string) =>
      edit(
        added(date),
        t("lessonDates.addedOn", { date: dateDay(date, locale) }),
        removed(date),
      ),
    remove: (date: string) =>
      edit(
        removed(date),
        t("lessonDates.removedOn", { date: dateDay(date, locale) }),
        added(date),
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

/** The course's class days over its quarters (slotledger `3eb157`): click
 * one to cancel it or hold it again, add a day the course meets, and the
 * lessons follow the classes that take place. */
export function LessonDatesDialog({
  opened,
  onClose,
  content,
  edits,
  locale,
}: {
  opened: boolean;
  onClose: () => void;
  content: CourseContent;
  edits: Edits;
  locale: string;
}) {
  const [date, setDate] = useState("");
  const taken = new Set(content.classes.map((day) => day.date));
  return (
    <Modal opened={opened} onClose={onClose} title={t("lessonDates.title")}>
      <p className="lessonDatesIntro">{t("lessonDates.intro")}</p>
      {content.classes.length === 0 ? (
        <EmptyState icon={CalendarDays} compact>
          {t("lessonDates.empty")}
        </EmptyState>
      ) : (
        <ol className="lessonDates">
          {content.classes.map((day) => {
            const runs = takesPlace(day.status);
            return (
              <li
                key={day.occurrence}
                className={cx(
                  day.held && "held",
                  day.occurrence === content.classAt && "now",
                  !runs && "off",
                )}
              >
                <UiButton
                  type="button"
                  className="lessonDatesDay"
                  aria-pressed={runs}
                  title={t(
                    runs ? "lessonDates.markCancelled" : "lessonDates.markHeld",
                  )}
                  onClick={() => edits.toggle(day)}
                >
                  <span className="lessonDatesWhen">
                    {classDay(day.occurrence, locale)}
                    <small>
                      {day.startTime}–{day.endTime}
                    </small>
                  </span>
                  <span className="lessonDatesLesson">
                    {day.label ? lessonName(day.label) : ""}
                  </span>
                  <span className="lessonDatesState">{statusText(day)}</span>
                </UiButton>
                {day.status === "added" ? (
                  <UiButton
                    type="button"
                    className="lessonDatesAside"
                    aria-label={t("lessonDates.removeDate", {
                      date: dateDay(day.date, locale),
                    })}
                    onClick={() => edits.remove(day.date)}
                  >
                    <X size={14} aria-hidden />
                  </UiButton>
                ) : day.source === "marked" ? (
                  <UiButton
                    type="button"
                    className="lessonDatesAside"
                    onClick={() => edits.reset(day.occurrence)}
                  >
                    {t("lessonDates.reset")}
                  </UiButton>
                ) : (
                  <span />
                )}
              </li>
            );
          })}
        </ol>
      )}
      <form
        className="lessonDatesAdd"
        onSubmit={(event) => {
          event.preventDefault();
          if (!date || taken.has(date)) return;
          edits.add(date);
          setDate("");
        }}
      >
        <UiInput
          type="date"
          aria-label={t("lessonDates.addDate")}
          min={content.classFrom ?? undefined}
          max={content.classTo ?? undefined}
          value={date}
          onChange={(event) => setDate(event.target.value)}
        />
        <Button type="submit" disabled={!date || taken.has(date)}>
          {t("lessonDates.addDate")}
        </Button>
      </form>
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
