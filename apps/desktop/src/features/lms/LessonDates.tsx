import {
  Button,
  EmptyState,
  Modal,
  Select,
  UiButton,
  cx,
} from "../../components/ui";
import { CalendarDays } from "lucide-react";
import type {
  ClassLesson,
  CourseContent,
  LessonSource,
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

const SOURCE = {
  marked: "lessonDates.sourceMarked",
  plan: "lessonDates.sourcePlan",
  counted: "lessonDates.sourceCounted",
} as const satisfies Record<LessonSource, string>;

/** A class's day as the lists and messages name it: 2026/10/05 (Mon). */
const classDay = (occurrence: string, locale: string) =>
  formatJst(occurrence, locale, { date: true, weekday: "short" });

/** The lesson changes Core offers for one course, each confirmed with Undo,
 * which puts back the marks Core read before it (`CourseContent.marks`). */
export function lessonEdits(
  courseId: string,
  content: CourseContent,
  locale: string,
  edit: EditLessons,
) {
  const undo: WorkspaceIntent = {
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
      undo,
    );
  };
  return {
    set,
    reset: (occurrence: string) =>
      edit(
        { kind: "removeLessonMark", courseId, occurrence },
        t("lessonDates.markRemoved", { date: classDay(occurrence, locale) }),
        undo,
      ),
    clear: () =>
      edit(
        { kind: "setLessonMarks", courseId, marks: [] },
        t("lessonDates.marksCleared"),
        undo,
      ),
  };
}

type Lesson = { id: number; label: string };
type Edits = ReturnType<typeof lessonEdits>;

/** The course's classes over its quarters with the lesson each is, every
 * one editable: Core matches them from the calendar and the course's
 * schedule, and a lesson set here carries on to the classes after it. */
export function LessonDatesDialog({
  opened,
  onClose,
  content,
  lessons,
  edits,
  locale,
}: {
  opened: boolean;
  onClose: () => void;
  content: CourseContent;
  lessons: Lesson[];
  edits: Edits;
  locale: string;
}) {
  const options = lessons.map((lesson) => ({
    value: String(lesson.id),
    label: lessonName(lesson.label),
  }));
  return (
    <Modal opened={opened} onClose={onClose} title={t("lessonDates.title")}>
      <p className="lessonDatesIntro">{t("lessonDates.intro")}</p>
      {content.classes.length === 0 ? (
        <EmptyState icon={CalendarDays} compact>
          {t("lessonDates.empty")}
        </EmptyState>
      ) : (
        <ol className="lessonDates">
          {content.classes.map((lesson) => (
            <li
              key={lesson.occurrence}
              className={cx(
                lesson.held && "held",
                lesson.occurrence === content.classAt && "now",
              )}
            >
              <span className="lessonDatesWhen">
                {classDay(lesson.occurrence, locale)}
                <small>
                  {lesson.startTime}–{lesson.endTime}
                </small>
              </span>
              <Select
                aria-label={t("lessonDates.lessonOf", {
                  date: classDay(lesson.occurrence, locale),
                })}
                data={options}
                value={
                  lesson.sectionId == null ? null : String(lesson.sectionId)
                }
                placeholder={t("lessonDates.noLesson")}
                onChange={(value) => {
                  const chosen = lessons.find((l) => String(l.id) === value);
                  if (chosen)
                    edits.set(lesson.occurrence, chosen.id, chosen.label);
                }}
              />
              <span className="lessonDatesSource">
                {lesson.source && t(SOURCE[lesson.source])}
              </span>
              {lesson.source === "marked" ? (
                <UiButton
                  type="button"
                  className="lessonDatesReset"
                  onClick={() => edits.reset(lesson.occurrence)}
                >
                  {t("lessonDates.reset")}
                </UiButton>
              ) : (
                <span />
              )}
            </li>
          ))}
        </ol>
      )}
      {content.marks.length > 0 && (
        <Button
          variant="subtle"
          className="lessonDatesClear"
          onClick={edits.clear}
        >
          {t("lessonDates.resetAll")}
        </Button>
      )}
    </Modal>
  );
}

/** Which class a lesson was: the course's class dates only, so a day
 * without its class cannot be chosen. */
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
  return (
    <Modal
      opened={lesson != null}
      onClose={onClose}
      title={
        lesson &&
        t("lessonDates.pickClass", { lesson: lessonName(lesson.label) })
      }
    >
      {classes.length === 0 ? (
        <EmptyState icon={CalendarDays} compact>
          {t("lessonDates.empty")}
        </EmptyState>
      ) : (
        <ol className="lessonDates picking">
          {classes.map((item) => (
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
