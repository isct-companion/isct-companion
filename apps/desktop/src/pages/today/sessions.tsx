import { MapPin } from "lucide-react";
import { useState, type CSSProperties, type ReactNode } from "react";
import { GuideTip } from "../../components/guide";
import { notify } from "../../components/notifications/notify";
import { zoomFrom } from "../../components/timetable/course-zoom";
import type { Block } from "../../components/timetable/timetable";
import {
  ContextMenu,
  Tag,
  UiButton,
  cx,
  type ContextAction,
} from "../../components/ui";
import type { CourseEntry } from "../../features/lms";
import type { SessionMark } from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import type { PersonalEvent } from "../../lib/model";
import { alternationLabel } from "../../lib/alternation";
import { periodsLabel } from "../../lib/periods";
import { courseEditors } from "../../store/course-editors";
import { workspaceActions } from "../../store/workspace";
import { ClassRoomEditor } from "./ClassRoomEditor";

/** What the Undo toast says after a session's mark changed. */
const SESSION_MARKED: Record<SessionMark, MessageKey> = {
  exam: "app.markedExam",
  quiz: "app.markedQuiz",
  cancelled: "app.markedCancelled",
  class: "app.markedClass",
};

const markSession = (block: Block, mark: SessionMark) =>
  void workspaceActions
    .mutate({ kind: "markSession", key: block.key, mark })
    .then(
      () =>
        notify.undoable(
          t(SESSION_MARKED[mark]),
          () =>
            void workspaceActions
              .mutate({ kind: "undoMarkSession", key: block.key })
              .catch(notify.error),
        ),
      notify.error,
    );

export type Sessions = {
  /** Absent when a click on the session has nothing to open. */
  open: (block: Block) => ((source?: HTMLElement) => void) | undefined;
  actions: (block: Block) => ContextAction[];
};

/** What a click and a right click do to a class, an exam or a personal event
 * wherever Today draws one, and the editor a right click can open. */
export function useSessions({
  events,
  readOnly,
  openLecture,
  openExam,
}: {
  events: readonly PersonalEvent[];
  readOnly: boolean;
  openLecture: (
    courseId: string,
    context?: Omit<CourseEntry, "courseId" | "request">,
  ) => void;
  openExam: (key: string, term: string) => void;
}): { sessions: Sessions; editor: ReactNode } {
  const [roomOf, setRoomOf] = useState<Block>();
  const open: Sessions["open"] = (block) => {
    if (block.kind === "event") {
      const event = events.find((item) => item.id === block.id);
      return event && !readOnly
        ? () => courseEditors.editEvent({ event, term: event.termId })
        : undefined;
    }
    const { termId, date, startTime, endTime } = block;
    if (block.kind === "exam" && termId)
      return () => openExam(block.key, termId);
    // An exam without its term opens its course, never a lecture under the
    // exam's own id.
    const courseId = block.kind === "exam" ? block.courseId : block.id;
    return courseId
      ? (source) => {
          if (source && block.kind === "course") zoomFrom(source);
          openLecture(courseId, { term: termId, date, startTime, endTime });
        }
      : undefined;
  };
  // The marks are exclusive: choosing the checked one again makes the session
  // a plain class, and Core keeps no mark when its sources already say so.
  const actions: Sessions["actions"] = (block) => {
    if (readOnly) return [];
    if (block.kind === "event") {
      const edit = open(block);
      return edit ? [{ label: t("common.edit"), run: () => edit() }] : [];
    }
    const state = block.mark;
    if (!state) return [];
    const marks: ContextAction[] = (
      [
        ["exam", t("common.markAsExam")],
        ["quiz", t("common.markAsQuiz")],
        ["cancelled", t("common.markAsCancelled")],
      ] as const
    ).map(([as, label]) => ({
      label,
      current: state === as,
      section: t("timetable.thisLesson"),
      run: () => markSession(block, state === as ? "class" : as),
    }));
    return block.roomEditable
      ? [
          ...marks,
          {
            label: t("timetable.changeRoom"),
            icon: MapPin,
            run: () => setRoomOf(block),
          },
        ]
      : marks;
  };
  return {
    sessions: { open, actions },
    editor: roomOf && (
      <ClassRoomEditor
        key={roomOf.key}
        block={roomOf}
        close={() => setRoomOf(undefined)}
      />
    ),
  };
}

/** A session as one button, in its course colour. */
export function SessionButton({
  block,
  sessions,
  tip = false,
  className,
  children,
}: {
  block: Block;
  sessions: Sessions;
  /** Carries the one-time hint about the right-click menu. */
  tip?: boolean;
  className: string;
  children: ReactNode;
}) {
  const open = sessions.open(block);
  const button = (
    <UiButton
      className={cx(className, block.cancelled && "cancelled")}
      style={{ "--course": block.color } as CSSProperties}
      // Not `disabled`: the right-click menu still works on it.
      aria-disabled={!open || undefined}
      onClick={(event) => open?.(event.currentTarget)}
    >
      {children}
    </UiButton>
  );
  return (
    <ContextMenu actions={sessions.actions(block)}>
      {tip ? (
        <GuideTip id="timetable-marks" text="timetable.rightClickAClassTo">
          {button}
        </GuideTip>
      ) : (
        button
      )}
    </ContextMenu>
  );
}

export const clockLabel = (time: string) => time.replace(/^0/, "");

/** `8:50–10:30`. */
export const sessionTimes = (block: Block) =>
  `${clockLabel(block.startTime)}–${clockLabel(block.endTime)}`;

/** The line under a session's title: that it is an exam or not held, its
 * room (tagged when it is not the usual one), and what it overlaps. */
export function SessionDetail({ block }: { block: Block }) {
  if (block.cancelled) return <small>{t("common.noClass")}</small>;
  const exam = block.kind === "exam";
  const place = block.roomLabel || block.subtitle;
  return (
    <small className="sessionDetail">
      {exam && (
        <Tag tone="course" variant={block.quiz ? "outline" : "solid"}>
          {t(block.quiz ? "common.quiz" : "common.exam")}
        </Tag>
      )}
      {block.sourceChanged && (
        <Tag tone="warn" title={t("exam.thePublishedTimetableChangedAfter")}>
          {t("common.timetableChanged")}
        </Tag>
      )}
      {block.usualRoom ? (
        <Tag
          tone="warn"
          title={t("timetable.notTheUsualRoom", { room: block.usualRoom })}
        >
          {place}
        </Tag>
      ) : (
        place && <span>{place}</span>
      )}
      {exam && block.periods && <span>{periodsLabel(block.periods)}</span>}
      {block.alternation && <span>{alternationLabel(block.alternation)}</span>}
      {block.conflictWith?.length ? (
        <span className="conflict">
          {t("today.overlapsCourses", {
            courses: block.conflictWith.join(", "),
          })}
        </span>
      ) : null}
    </small>
  );
}
