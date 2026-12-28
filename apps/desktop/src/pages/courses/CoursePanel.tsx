import {
  BookOpen,
  CalendarClock,
  Eye,
  EyeOff,
  Files,
  Globe,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react";
import { Button, CloseButton } from "@mantine/core";
import type { ReactNode } from "react";
import { useEventListener } from "usehooks-ts";
import { examWhen } from "../../components/exams/ExamCards";
import { dayShort } from "../../components/timetable/timetable";
import { t } from "../../i18n";
import type { Course } from "../../lib/model";
import { tokyoDate } from "../../lib/civil-date";
import { creditText } from "../../lib/academic";
import { clashText, type FinderCourse } from "../../lib/course-query";
import type {
  CourseConflict,
  CourseTimetableControl,
  FinderClash,
} from "../../generated/persistence";
import { notify } from "../../components/notifications/notify";
import { useScheduleQuery } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import { workspaceActions } from "../../store/workspace";
import { ClassGroupSwitch } from "./ClassGroupPicker";
import { Syllabus } from "../../components/courses/Syllabus";
import { PlaceButton } from "../../components/courses/PlaceButton";
import courseHue from "../../components/courses/course-hue.module.scss";
import styles from "./courses.module.scss";
import clsx from "clsx";

const ICON = { size: 14, strokeWidth: 1.75, "aria-hidden": true } as const;

/**
 * The Timetable's planning panel. A timetable course and a search result open
 * the same frame: the facts that decide a timetable, the syllabus, and the
 * action that changes the timetable. Studying the course lives in Lectures.
 */
function PlanningPanel({
  title,
  subtitle,
  instructor,
  color,
  places,
  close,
  notice,
  children,
  foot,
}: {
  title: string;
  subtitle: string;
  instructor: string;
  color?: string;
  /** Where else the course opens, beside Close. */
  places?: ReactNode;
  close: () => void;
  notice?: ReactNode;
  children: ReactNode;
  foot?: ReactNode;
}) {
  // Escape closes the panel unless an overlay above it takes the key first.
  // The listener goes with the page: a hidden Activity removes it.
  useEventListener("keydown", (event) => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    if (
      document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')
    )
      return;
    close();
  });
  return (
    <aside
      className={clsx(styles.listCard, styles.coursePanel)}
      style={color ? ({ "--course": color } as React.CSSProperties) : undefined}
    >
      <header className={courseHue.courseHue}>
        <div>
          <span>{subtitle}</span>
          {places && <div className={styles.coursePanelPlaces}>{places}</div>}
          <CloseButton aria-label={t("common.close")} onClick={close} />
        </div>
        <b>{title}</b>
        {instructor && <span>{instructor}</span>}
      </header>
      {notice}
      <div className={styles.coursePanelBody}>{children}</div>
      {foot && <footer className={styles.coursePanelFoot}>{foot}</footer>}
    </aside>
  );
}

/**
 * A timetable course. Removing lives only here, at the bottom, so it always
 * takes two clicks.
 */
export function CoursePanel({
  course,
  readOnly,
  close,
  timetable,
  removePlan,
  showOnTimetable,
  edit,
  editIntensive,
  openWeb,
  openLecture,
  openPastExams,
  conflicts = [],
  conflictRemoval,
  openCourse,
  findOtherTimes,
}: {
  course: Course;
  readOnly: boolean;
  close: () => void;
  timetable?: CourseTimetableControl | null;
  removePlan?: () => void;
  showOnTimetable: (on: boolean) => void;
  edit: () => void;
  editIntensive: () => void;
  /** Opens an official URL in the Web page. */
  openWeb: (url: string) => void;
  /** Opens the course in Lectures, where its materials and work live. */
  openLecture: () => void;
  openPastExams?: () => void;
  /** This course's clashes on the quarter template, from Core. */
  conflicts?: CourseConflict[];
  /** Takes a clashing course off the timetable; none for one only the school
   * removes. */
  conflictRemoval?: (courseId: string) => (() => void) | undefined;
  /** Shows another timetable course in this panel. */
  openCourse?: (courseId: string) => void;
  /** Searches the syllabus for this course's other class times. */
  findOtherTimes?: () => void;
}) {
  const now = useClock();
  const detail = useScheduleQuery({
    kind: "courseDetail",
    courseId: course.id,
    now,
  }).value;
  const groupChoices = (
    useScheduleQuery({
      kind: "classGroups",
      today: tokyoDate(new Date(now)),
    }).value ?? []
  ).filter((choice) => choice.courses.some((item) => item.id === course.id));
  const exams = detail?.exams ?? [];
  const notice = conflicts.length > 0 && (
    <section
      className={styles.coursePanelConflict}
      aria-label={t("courses.timeConflict")}
    >
      <b>{t("courses.timeConflict")}</b>
      <ul>
        {conflicts.map((conflict) => {
          const remove =
            conflict.withCourseId && conflictRemoval?.(conflict.withCourseId);
          return (
            <li
              key={`${conflict.day}-${conflict.startTime}-${conflict.withCourseId ?? conflict.withTitle}`}
            >
              <span>
                {t(dayShort[conflict.day - 1])} {conflict.startTime}–
                {conflict.endTime}
              </span>
              <span>{conflict.withTitle}</span>
              {conflict.withCourseId && openCourse && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  onClick={() => openCourse(conflict.withCourseId!)}
                >
                  {t("courses.open")}
                </Button>
              )}
              {remove && (
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="danger"
                  onClick={remove}
                >
                  {t("common.remove")}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {!readOnly && findOtherTimes && (
        <Button size="xs" variant="light" onClick={findOtherTimes}>
          {t("courses.findAnotherClassTime")}
        </Button>
      )}
    </section>
  );
  /** A meeting's room, with where it is when that is known. */
  const roomLine = (label: string) =>
    detail?.rooms.find((room) => room.label === label)?.line ?? label;
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.termId.replace("-", " ")}`}
      instructor={course.instructor}
      color={course.color}
      places={
        <>
          <PlaceButton
            icon={BookOpen}
            label={t("common.lectures")}
            title={t("courses.openInLectures")}
            open={openLecture}
          />
          {openPastExams && (
            <PlaceButton
              icon={Files}
              label={t("examShare.title")}
              title={t("examShare.openCourse")}
              open={openPastExams}
            />
          )}
          {detail?.lmsUrl && (
            <PlaceButton
              icon={Globe}
              label="LMS"
              title={t("courses.openLms")}
              open={() => openWeb(detail.lmsUrl!)}
            />
          )}
        </>
      }
      close={close}
      notice={notice}
      foot={
        !readOnly && (
          <>
            {!course.meetings.length && (
              <Button
                variant="subtle"
                leftSection={<CalendarClock {...ICON} />}
                onClick={editIntensive}
              >
                {t("courses.intensiveDates")}
              </Button>
            )}
            <Button
              variant="subtle"
              leftSection={<Pencil {...ICON} />}
              onClick={edit}
            >
              {t("common.edit")}
            </Button>
            {removePlan && (
              <Button
                color="danger"
                variant="subtle"
                leftSection={<Trash2 {...ICON} />}
                onClick={removePlan}
              >
                {t("courses.removeCoursePlan")}
              </Button>
            )}
            {timetable?.kind === "manual" && timetable.visible && (
              <Button
                color="danger"
                variant="subtle"
                leftSection={<Trash2 {...ICON} />}
                onClick={() => showOnTimetable(false)}
              >
                {t("common.remove")}
              </Button>
            )}
            {timetable?.kind === "lms" && (
              <Button
                variant="subtle"
                leftSection={
                  timetable.visible ? <EyeOff {...ICON} /> : <Eye {...ICON} />
                }
                onClick={() => showOnTimetable(!timetable.visible)}
              >
                {t(
                  timetable.visible
                    ? "courses.hideLmsTimetable"
                    : "courses.showLmsTimetable",
                )}
              </Button>
            )}
          </>
        )
      }
    >
      <dl>
        <dt>{t("common.schedule")}</dt>
        <dd>
          {detail &&
            (detail.meetings.length ? (
              <MeetingTimes
                meetings={detail.meetings.flatMap((meeting) =>
                  meeting.days.map((day) => ({
                    day,
                    time: `${meeting.startTime}–${meeting.endTime}`,
                    room: roomLine(meeting.roomLabel),
                  })),
                )}
              />
            ) : (
              t("timetable.intensiveUnscheduled")
            ))}
          {detail?.rooms.map(
            (room) =>
              room.line &&
              !detail.meetings.some(
                (meeting) => meeting.roomLabel === room.label,
              ) && <small key={room.label}>{room.line}</small>,
          )}
          {detail?.roomConflicts.map((conflict) => (
            <small
              className={styles.roomConflict}
              key={`${conflict.room}:${conflict.schoolRoom}`}
            >
              {t("courses.roomChangedBySchool", {
                room: conflict.room,
                school: conflict.schoolRoom,
              })}
            </small>
          ))}
        </dd>
        {groupChoices.length > 0 && (
          <>
            <dt>{t("courses.physicsGroup")}</dt>
            <dd>
              {groupChoices.map((choice) => (
                <ClassGroupSwitch
                  key={choice.semester}
                  choice={choice}
                  onChange={(group) =>
                    void workspaceActions
                      .setClassGroup(choice.semester, group)
                      .catch(notify.error)
                  }
                />
              ))}
            </dd>
          </>
        )}
        <dt>{t("courses.credits")}</dt>
        <dd>{creditText(course.creditSplit, t, course.credits)}</dd>
        {exams.length > 0 && (
          <>
            {/* One line each: enough to see a clash while planning; the
                cards and their editor are in Lectures. */}
            <dt>{t("common.exams")}</dt>
            <dd>
              {exams.map((exam) => (
                <div key={exam.key}>{examWhen(exam)}</div>
              ))}
            </dd>
          </>
        )}
      </dl>
      {detail && <Syllabus key={detail.syllabusUrl} url={detail.syllabusUrl} />}
    </PlanningPanel>
  );
}

interface MeetingTime {
  day?: number;
  time: string;
  room: string;
}

/** When a course meets, each room said once under its times and each time once
 * after its days. */
function MeetingTimes({ meetings }: { meetings: MeetingTime[] }) {
  const rooms = new Map<string, Map<string, string[]>>();
  for (const { day, time, room } of meetings) {
    const times = rooms.get(room) ?? new Map<string, string[]>();
    const days = times.get(time) ?? [];
    if (day) days.push(t(dayShort[day - 1]));
    rooms.set(room, times.set(time, days));
  }
  return [...rooms].map(([room, times]) => (
    <div key={room}>
      {[...times].map(([time, days]) => (
        <div key={time}>
          {days.join(" / ")} {time}
        </div>
      ))}
      {room && <small>{room}</small>}
    </div>
  ));
}

/** A syllabus search result, with Add at the bottom. */
export function OfferingPanel({
  course,
  placed,
  clashes,
  readOnly,
  close,
  add,
}: {
  course: FinderCourse;
  placed: boolean;
  /** What Add would put it beside. */
  clashes: FinderClash[];
  readOnly: boolean;
  close: () => void;
  add: () => void;
}) {
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.quarters.join(" ")}`}
      instructor={course.instructors.join(" / ")}
      close={close}
      foot={
        !readOnly && (
          <>
            {!placed && clashes.length > 0 && (
              <span className={styles.coursePanelNote}>
                {clashText(clashes)}
              </span>
            )}
            <Button
              disabled={placed}
              leftSection={!placed && <Plus {...ICON} />}
              onClick={add}
            >
              {placed ? t("courses.onTimetable") : t("common.add")}
            </Button>
          </>
        )
      }
    >
      <dl>
        <dt>{t("common.schedule")}</dt>
        <dd>
          {course.schedule.length ? (
            <MeetingTimes
              meetings={course.schedule.map((entry) =>
                entry.kind === "weekly" && entry.day && entry.periods
                  ? {
                      day: entry.day,
                      time: `${entry.periods[0]}-${entry.periods[1]}`,
                      room: entry.room ?? "",
                    }
                  : {
                      time: t("timetable.intensiveUnscheduled"),
                      room: entry.room ?? "",
                    },
              )}
            />
          ) : (
            "—"
          )}
        </dd>
        <dt>{t("courses.credits")}</dt>
        <dd>{creditText(course.credits, t)}</dd>
      </dl>
      <Syllabus key={course.syllabusUrl} url={course.syllabusUrl} />
    </PlanningPanel>
  );
}
