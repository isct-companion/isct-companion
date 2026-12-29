import { useState } from "react";
import {
  Button,
  EmptyState,
  Menu,
  Badge,
  NavLink,
  Text,
  TextInput,
  UnstyledButton,
  Group,
  Stack,
} from "@mantine/core";
import clsx from "clsx";
import {
  FormActions,
  IconButton,
  MenuActions,
  Modal,
} from "../../components/ui";
import { CalendarDays, Redo2, Undo2, X } from "lucide-react";
import type {
  ClassDayDraft,
  ClassDayEdit,
  ClassLesson,
  CourseContent,
  SessionMark,
} from "../../generated/persistence";
import { scheduleQuery, useScheduleQuery } from "../../api/core-query";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { formatJst } from "../../lib/civil-date";
import { t, type MessageKey } from "../../i18n";
import styles from "./lms.module.scss";

/** Sends a lesson change; the page confirms it with `message` and an Undo
 * that sends `undo`. */
export type EditLessons = (
  intent: WorkspaceIntent,
  message: string,
  undo: WorkspaceIntent,
) => void;

/** A rail label as the desktop words it: Core's lesson number in the UI
 * language, another series (演習 3) as Core labels it. */
export const lessonName = (label: Named) =>
  label.labelNumber != null
    ? t("lms.lessonNumber", { number: label.labelNumber })
    : (label.label ?? "");

/** A label and, when it is a bare lesson number, that number (Core's
 * `labelNumber`). */
type Named = { label: string | null; labelNumber: number | null };

/** A class's day as the lists and messages name it: 2026/10/05 (Mon). */
const classDay = (occurrence: string, locale: string) =>
  formatJst(occurrence, locale, { date: true, weekday: "short" });

/** A date (`YYYY-MM-DD`) as a class day. */
const dateDay = (date: string, locale: string) =>
  classDay(`${date}T00:00:00+09:00`, locale);

/** A class day's types, worded as the timetable's menu words its marks. */
const DAY_TYPES: [SessionMark, MessageKey][] = [
  ["class", "common.markAsClass"],
  ["exam", "common.markAsExam"],
  ["quiz", "common.markAsQuiz"],
  ["cancelled", "common.markAsCancelled"],
];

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
  const set = (occurrence: string, sectionId: number, label: Named) => {
    // The shortcut's class says whether it is today's or the next one.
    const shortcut = occurrence === content.classAt;
    const today = shortcut && content.classAtToday;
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
    /** Saves the class-days draft at once; Undo puts back how it was. */
    saveDays: (draft: ClassDayDraft) =>
      edit({ kind: "editClassDays", courseId, draft }, t("lessonDates.saved"), {
        kind: "undoClassDays",
        courseId,
      }),
  };
}

type Lesson = Named & { id: number };
type Edits = ReturnType<typeof lessonEdits>;

/** What a class day's tag says, when it does not simply take place. */
function statusText(day: ClassLesson) {
  switch (day.status) {
    case "added":
      return t("lessonDates.added");
    case "quiz":
      return t("lessonDates.quiz");
    case "exam":
      return t("lessonDates.exam");
    case "cancelled":
      return t("lessonDates.cancelled");
    case "closed":
      return day.closed ?? t("lessonDates.closed");
    default:
      return "";
  }
}

const EMPTY_DRAFT: ClassDayDraft = { marks: [], add: [], remove: [] };

/** The course's class days as chips (slotledger `3eb157`): click one for
 * the timetable's type menu, Shift- or Ctrl-click to set several at once,
 * add a day (or Quick add the next one), undo or redo a step, and Save
 * writes it all at once. Core previews the draft, so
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
  // The day whose type menu is open, and the days picked to set together.
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  // Core previews the draft; the last answer stays on screen meanwhile.
  const view = useScheduleQuery(
    { kind: "classDays", courseId, now, draft },
    opened,
  ).value;
  // Core makes each change to the draft (`ClassDayEdit`); the editor keeps
  // the drafts it gets back for Undo and Redo.
  const apply = (edit: ClassDayEdit) =>
    void scheduleQuery({
      kind: "classDays",
      courseId,
      now,
      draft,
      edit,
    }).then((next) => {
      if (!next) return;
      setUndo(draft);
      setRedo(null);
      setDraft(next.draft);
    });
  const setType = (days: ClassLesson[], mark: SessionMark) =>
    apply({
      kind: "mark",
      occurrences: days.map((day) => day.occurrence),
      mark,
    });
  const close = () => {
    setPicked(new Set());
    setMenuFor(null);
    setDraft(EMPTY_DRAFT);
    setUndo(null);
    setRedo(null);
    setDate("");
    onClose();
  };
  const classes = view?.classes ?? [];
  return (
    <Modal opened={opened} onClose={close} title={t("lessonDates.title")}>
      <Text size="sm" c="muted" mb="space6">
        {t("lessonDates.intro")}
      </Text>
      {view && classes.length === 0 ? (
        <EmptyState
          icon={<CalendarDays />}
          size="sm"
          description={t("lessonDates.empty")}
        />
      ) : (
        <Group component="ul" gap="space3">
          {classes.map((day) => {
            const struck = day.meets ? undefined : "line-through";
            return (
              <Menu
                key={day.occurrence}
                opened={menuFor === day.occurrence}
                // The chip opens its own menu: with a modifier key held, a
                // click picks the day instead.
                onChange={(open) => {
                  if (!open) setMenuFor(null);
                }}
                position="bottom-start"
              >
                <Group
                  component="li"
                  gap={0}
                  align="stretch"
                  wrap="nowrap"
                  className={clsx(
                    styles.classDayChip,
                    !day.meets && styles.off,
                    day.status === "exam" && styles.exam,
                    day.status === "added" && styles.added,
                    day.edited && styles.edited,
                    picked.has(day.occurrence) && styles.picked,
                  )}
                >
                  <Menu.Target>
                    <UnstyledButton
                      px="space4"
                      py="space2"
                      bdrs="xs"
                      c={day.meets ? "ink" : "muted"}
                      aria-pressed={picked.has(day.occurrence)}
                      onClick={(event) => {
                        if (event.shiftKey || event.ctrlKey || event.metaKey) {
                          const next = new Set(picked);
                          if (!next.delete(day.occurrence))
                            next.add(day.occurrence);
                          setPicked(next);
                        } else setMenuFor(day.occurrence);
                      }}
                    >
                      <Text
                        component="span"
                        display="block"
                        size="sm"
                        lh="inherit"
                        c="muted"
                        td={struck}
                      >
                        {formatJst(day.occurrence, locale, {
                          date: true,
                          weekday: "short",
                        })}
                      </Text>
                      <Group
                        component="span"
                        gap="space2"
                        wrap="nowrap"
                        fz="xs"
                        fw="var(--type-block-weight)"
                        td={struck}
                      >
                        {/* The timetable's tags: an exam solid, a quiz
                          outlined before its lesson. */}
                        {day.status === "exam" ? (
                          <Badge variant="filled" color="accent">
                            {t("common.exam")}
                          </Badge>
                        ) : day.status === "quiz" ? (
                          <>
                            <Badge variant="outline" color="accent">
                              {t("common.quiz")}
                            </Badge>
                            {lessonName(day)}
                          </>
                        ) : day.label ? (
                          lessonName(day)
                        ) : (
                          statusText(day)
                        )}
                      </Group>
                    </UnstyledButton>
                  </Menu.Target>
                  {day.status === "added" && (
                    <UnstyledButton
                      pe="space3"
                      lh={0}
                      c="accent"
                      aria-label={t("lessonDates.removeDate", {
                        date: dateDay(day.date, locale),
                      })}
                      onClick={() =>
                        apply({ kind: "remove", occurrence: day.occurrence })
                      }
                    >
                      <X size={12} aria-hidden />
                    </UnstyledButton>
                  )}
                </Group>
                <Menu.Dropdown>
                  <MenuActions
                    actions={DAY_TYPES.map(([mark, label]) => ({
                      label: t(label),
                      current: day.mark === mark,
                      run: () => setType([day], mark),
                    }))}
                  />
                </Menu.Dropdown>
              </Menu>
            );
          })}
        </Group>
      )}
      {picked.size > 0 && (
        <Group gap="space3" mt="space5" role="toolbar">
          <Text component="span" size="sm" c="muted">
            {t("lessonDates.picked", { count: picked.size })}
          </Text>
          {DAY_TYPES.map(([mark, label]) => (
            <Button
              key={mark}
              variant="subtle"
              onClick={() => {
                setType(
                  classes.filter((day) => picked.has(day.occurrence)),
                  mark,
                );
                setPicked(new Set());
              }}
            >
              {t(label)}
            </Button>
          ))}
          <IconButton
            label={t("common.clear")}
            onClick={() => setPicked(new Set())}
          >
            <X size={16} aria-hidden />
          </IconButton>
        </Group>
      )}
      {view?.tooMany && (
        <Text size="sm" c="warn" mt="space5" role="status">
          {t("lessonDates.tooMany", { held: view.held, lessons: view.lessons })}
        </Text>
      )}
      <Group gap="space4" mt="space7">
        <TextInput
          type="date"
          aria-label={t("lessonDates.addDate")}
          min={view?.classFrom ?? undefined}
          max={view?.classTo ?? undefined}
          value={date}
          onChange={(event) => setDate(event.target.value)}
        />
        <Button
          variant="subtle"
          disabled={!date || view?.takenDates.includes(date)}
          onClick={() => {
            apply({ kind: "add", date });
            setDate("");
          }}
        >
          {t("lessonDates.addDate")}
        </Button>
        {view?.quickAdd && (
          <Button
            variant="subtle"
            onClick={() => apply({ kind: "add", date: view.quickAdd! })}
          >
            {t("lessonDates.quickAdd", {
              date: dateDay(view.quickAdd, locale),
            })}
          </Button>
        )}
      </Group>
      <FormActions
        mt="space7"
        onCancel={close}
        submitProps={{
          type: "button",
          disabled: !view?.unsaved,
          onClick: () => {
            edits.saveDays(draft);
            close();
          },
        }}
        start={
          <Group gap="space1">
            <IconButton
              label={t("common.undo")}
              disabled={!undo}
              onClick={() => {
                if (!undo) return;
                setRedo(draft);
                setDraft(undo);
                setUndo(null);
              }}
            >
              <Undo2 size={16} aria-hidden />
            </IconButton>
            <IconButton
              label={t("lessonDates.redo")}
              disabled={!redo}
              onClick={() => {
                if (!redo) return;
                setUndo(draft);
                setDraft(redo);
                setRedo(null);
              }}
            >
              <Redo2 size={16} aria-hidden />
            </IconButton>
          </Group>
        }
      />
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
  const held = classes.filter((day) => day.takesPlace);
  return (
    <Modal
      opened={lesson != null}
      onClose={onClose}
      title={
        lesson && t("lessonDates.pickClass", { lesson: lessonName(lesson) })
      }
    >
      {held.length === 0 ? (
        <EmptyState
          icon={<CalendarDays />}
          size="sm"
          description={t("lessonDates.empty")}
        />
      ) : (
        <Stack component="ol" gap={0}>
          {held.map((item) => (
            <li key={item.occurrence}>
              <NavLink
                component="button"
                type="button"
                c={item.held ? "muted" : undefined}
                label={classDay(item.occurrence, locale)}
                description={`${item.startTime}–${item.endTime}`}
                rightSection={
                  <Text component="span" size="sm" c="muted">
                    {lessonName(item)}
                  </Text>
                }
                onClick={() => {
                  if (!lesson) return;
                  edits.set(item.occurrence, lesson.id, lesson);
                  onClose();
                }}
              />
            </li>
          ))}
        </Stack>
      )}
    </Modal>
  );
}
