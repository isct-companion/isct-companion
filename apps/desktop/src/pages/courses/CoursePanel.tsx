import { Button, Paper, SegmentedControl, Tooltip } from "../../components/ui";
import type { ReactNode } from "react";
import { useEventListener } from "usehooks-ts";
import { openExternalUrl } from "../../platform/external-url";
import { examWhen } from "../../components/exams/ExamCards";
import { dayShort } from "../../components/timetable/timetable";
import { t } from "../../i18n";
import type { ClassGroupChoice, Course } from "../../lib/model";
import { tokyoDate } from "../../lib/civil-date";
import { creditText } from "../../lib/academic";
import { clashText, DAYS, type FinderCourse } from "../../lib/course-query";
import type {
  CourseConflict,
  CourseTimetableControl,
  FinderClash,
} from "../../generated/persistence";
import { notify } from "../../components/notifications/notify";
import { useScheduleQuery, type CourseDetail } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import { workspaceActions } from "../../store/workspace";
import { ClassGroupSwitch } from "./ClassGroupPicker";
import { SyllabusFrame } from "../../components/courses/syllabus-frame";
import { desktopBridge } from "../../platform/native";
import { SubjectPane } from "../course-reviews/SubjectPane";

/**
 * The Timetable's planning panel. A timetable course and a search result open
 * the same frame: the facts that decide a timetable, the syllabus, and the
 * action that changes the timetable. Studying the course lives in Lectures.
 */
function PlanningPanel({
  title,
  subtitle,
  color,
  close,
  notice,
  children,
  foot,
}: {
  title: string;
  subtitle: string;
  color?: string;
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
    <Paper
      component="aside"
      className="listCard coursePanel"
      withBorder
      shadow="xs"
      style={color ? ({ "--course": color } as React.CSSProperties) : undefined}
    >
      <header>
        <div className="finderTitle">
          <b>{title}</b>
          <span>{subtitle}</span>
        </div>
        <div className="courseListTools">
          <button type="button" onClick={close}>
            {t("common.close")}
          </button>
        </div>
      </header>
      {notice}
      <div className="coursePanelBody">{children}</div>
      {foot && <footer className="coursePanelFoot">{foot}</footer>}
    </Paper>
  );
}

/** What a planning panel shows below its facts. The page keeps it, so the
 * next course opens at the same one. */
export type PanelView = "syllabus" | "reviews";
type PanelReadingState = {
  view: PanelView;
  setView: (view: PanelView) => void;
  /** Opens Settings → Anonymous identity. */
  openIdentity: () => void;
};

/** The syllabus or the course reviews, one switch apart, so courses compare
 * without leaving the timetable. */
function PanelReading({
  courseId,
  syllabusUrl,
  view,
  setView,
  openIdentity,
}: PanelReadingState & { courseId: string; syllabusUrl?: string | null }) {
  if (!desktopBridge?.courseReviews) return <SyllabusFrame url={syllabusUrl} />;
  return (
    <>
      <SegmentedControl
        size="xs"
        aria-label={t("courseInfo.title")}
        value={view}
        onChange={(next) => setView(next as PanelView)}
        data={[
          { value: "syllabus", label: t("common.syllabus") },
          { value: "reviews", label: t("courseInfo.reviews") },
        ]}
      />
      {view === "syllabus" ? (
        <SyllabusFrame url={syllabusUrl} />
      ) : (
        <SubjectPane
          target={{ subject: null, courseId }}
          openSettings={openIdentity}
        />
      )}
    </>
  );
}

/** Opens in the app's Web page; the ↗ next to it opens the system browser. */
function OfficialLink({
  url,
  label,
  openWeb,
}: {
  url: string;
  label: ReactNode;
  openWeb: (url: string) => void;
}) {
  return (
    <span className="officialLink">
      <button type="button" onClick={() => openWeb(url)}>
        {label}
      </button>
      <Tooltip label={t("common.openInBrowser")}>
        <button
          type="button"
          className="officialOutside"
          aria-label={t("common.openInBrowser")}
          onClick={() => void openExternalUrl(url).catch(() => undefined)}
        >
          ↗
        </button>
      </Tooltip>
    </span>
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
  reading,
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
  reading: PanelReadingState;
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
  const detail = useScheduleQuery<CourseDetail>({
    kind: "courseDetail",
    courseId: course.id,
    now,
  }).value;
  const groupChoices = (
    useScheduleQuery<ClassGroupChoice[]>({
      kind: "classGroups",
      today: tokyoDate(new Date(now)),
    }).value ?? []
  ).filter((choice) => choice.courses.some((item) => item.id === course.id));
  const exams = detail?.exams ?? [];
  const notice = conflicts.length > 0 && (
    <section
      className="coursePanelConflict"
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
              <span className="num">
                {DAYS[conflict.day - 1]} {conflict.startTime}–{conflict.endTime}
              </span>
              <span>{conflict.withTitle}</span>
              {conflict.withCourseId && openCourse && (
                <button
                  type="button"
                  className="textButton"
                  onClick={() => openCourse(conflict.withCourseId!)}
                >
                  {t("courses.open")}
                </button>
              )}
              {remove && (
                <button type="button" className="textButton" onClick={remove}>
                  {t("common.remove")}
                </button>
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
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.termId.replace("-", " ")}`}
      color={course.color}
      close={close}
      notice={notice}
      foot={
        !readOnly && (
          <>
            {!course.meetings.length && (
              <Button variant="default" onClick={editIntensive}>
                {t("courses.intensiveDates")}
              </Button>
            )}
            <Button variant="default" onClick={edit}>
              {t("common.edit")}
            </Button>
            {removePlan && (
              <Button color="red" variant="light" onClick={removePlan}>
                {t("courses.removeCoursePlan")}
              </Button>
            )}
            {timetable?.kind === "manual" && timetable.visible && (
              <Button
                color="red"
                variant="light"
                onClick={() => showOnTimetable(false)}
              >
                {t("common.remove")}
              </Button>
            )}
            {timetable?.kind === "lms" && (
              <Button
                variant="default"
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
            (detail.meetings.length
              ? detail.meetings.map((meeting, index) => (
                  <div key={index}>
                    {meeting.days
                      .map((day) => t(dayShort[day - 1]))
                      .join(" / ")}{" "}
                    {meeting.startTime}–{meeting.endTime}
                    {meeting.roomLabel ? ` · ${meeting.roomLabel}` : ""}
                  </div>
                ))
              : t("timetable.intensiveUnscheduled"))}
          {detail?.rooms.map(
            (room) => room.line && <small key={room.label}>{room.line}</small>,
          )}
          {detail?.roomConflicts.map((conflict) => (
            <small
              className="roomConflict"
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
        <dt>{t("courses.instructor")}</dt>
        <dd>{course.instructor || "—"}</dd>
        <dt>{t("courses.credits")}</dt>
        <dd>{creditText(course.creditSplit, t, course.credits)}</dd>
        {detail?.format && (
          <>
            <dt>{t("courses.format")}</dt>
            <dd>{detail.format.kinds.join(" / ") || "—"}</dd>
          </>
        )}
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
      <div className="coursePanelLinks">
        <Button size="xs" variant="light" onClick={openLecture}>
          {t("courses.openInLectures")}
        </Button>
        {openPastExams && (
          <Button size="xs" variant="light" onClick={openPastExams}>
            {t("examShare.openCourse")}
          </Button>
        )}
        {detail?.lmsUrl && (
          <OfficialLink url={detail.lmsUrl} label="LMS" openWeb={openWeb} />
        )}
      </div>
      <PanelReading
        {...reading}
        courseId={course.id}
        syllabusUrl={detail?.syllabusUrl}
      />
    </PlanningPanel>
  );
}

/** A syllabus search result, with Add at the bottom. */
export function OfferingPanel({
  course,
  placed,
  clashes,
  readOnly,
  close,
  add,
  openPastExams,
  reading,
}: {
  course: FinderCourse;
  placed: boolean;
  /** What Add would put it beside. */
  clashes: FinderClash[];
  readOnly: boolean;
  close: () => void;
  add: () => void;
  openPastExams?: () => void;
  reading: PanelReadingState;
}) {
  const times = course.schedule
    .map((entry) => {
      const time =
        entry.kind === "weekly" && entry.day && entry.periods
          ? `${DAYS[entry.day - 1]}${entry.periods[0]}-${entry.periods[1]}`
          : t("timetable.intensiveUnscheduled");
      return entry.room ? `${time} · ${entry.room}` : time;
    })
    .join(" / ");
  return (
    <PlanningPanel
      title={course.title}
      subtitle={`${course.code} · ${course.quarters.join(" ")}`}
      close={close}
      foot={
        !readOnly && (
          <>
            {!placed && clashes.length > 0 && (
              <span className="coursePanelNote">{clashText(clashes)}</span>
            )}
            <Button disabled={placed} onClick={add}>
              {placed ? t("courses.onTimetable") : t("common.add")}
            </Button>
          </>
        )
      }
    >
      <dl>
        <dt>{t("common.schedule")}</dt>
        <dd>{times || "—"}</dd>
        <dt>{t("courses.instructor")}</dt>
        <dd>{course.instructors.join(" / ") || "—"}</dd>
        <dt>{t("courses.credits")}</dt>
        <dd>{creditText(course.credits, t)}</dd>
        <dt>{t("courses.format")}</dt>
        <dd>{course.format.kinds.join(" / ") || "—"}</dd>
      </dl>
      {openPastExams && (
        <div className="coursePanelLinks">
          <Button size="xs" variant="light" onClick={openPastExams}>
            {t("examShare.openCourse")}
          </Button>
        </div>
      )}
      <PanelReading
        {...reading}
        courseId={course.id}
        syllabusUrl={course.syllabusUrl}
      />
    </PlanningPanel>
  );
}
