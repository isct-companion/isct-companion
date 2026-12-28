import {
  Alert,
  Button,
  Menu,
  Paper,
  SegmentedControl,
  Tooltip,
} from "../../components/ui";
import { PLAN_STATES } from "./usePlan";
import type { ReactNode } from "react";
import { useEventListener } from "usehooks-ts";
import { examWhen } from "../../components/exams/ExamCards";
import { dayShort } from "../../components/timetable/timetable";
import { t } from "../../i18n";
import { OfficialLink } from "../../components/ExternalLink";
import type { ClassGroupChoice, Course, TermId } from "../../lib/model";
import { tokyoDate } from "../../lib/civil-date";
import { creditText, termLabel } from "../../lib/academic";
import {
  classLabel,
  clashText,
  DAYS,
  scheduleText,
  type FinderCourse,
} from "../../lib/course-query";
import { trialText } from "../../lib/trial";
import type {
  CourseConflict,
  CourseTimetableControl,
  FinderClash,
  PlanMove,
  PlanState,
  TrialDraft,
} from "../../generated/persistence";
import { notify } from "../../components/notifications/notify";
import { useScheduleQuery, type CourseDetail } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import { workspaceActions } from "../../store/workspace";
import { ClassGroupSwitch } from "./ClassGroupPicker";
import { SyllabusFrame } from "../../components/courses/syllabus-frame";

/**
 * The Timetable's planning panel. A timetable course and a search result open
 * the same frame: the facts that decide a timetable, the syllabus, and the
 * action that changes the timetable. Studying the course lives in Lectures.
 */
export function PlanningPanel({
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

/** A menu of other places for a draft, each with what it would clash with
 * there: none, or its times unknown (`clashes` null). */
function DraftMenu({
  label,
  items,
  busy,
}: {
  label: string;
  items: {
    key: string;
    text: string;
    clashes: FinderClash[] | null;
    run: () => void;
  }[];
  busy: boolean;
}) {
  if (!items.length) return null;
  return (
    <Menu position="top-start">
      <Menu.Target>
        <Button size="xs" variant="light" disabled={busy}>
          {label}
        </Button>
      </Menu.Target>
      <Menu.Dropdown>
        {items.map(({ key, text, clashes, run }) => (
          <Menu.Item key={key} onClick={run}>
            {[
              text,
              clashes === null
                ? t("courses.clashGroups.moveTimesUnknown")
                : clashText(clashes) || t("courses.clashGroups.noClash"),
            ].join(" · ")}
          </Menu.Item>
        ))}
      </Menu.Dropdown>
    </Menu>
  );
}

/** A draft's ways to another place: another class of its course, or its
 * quarter of another year. The course panel and the year's clashes share
 * them. */
export function DraftMoves({
  move,
  busy,
  changeClass,
  moveTo,
}: {
  move: PlanMove;
  busy: boolean;
  changeClass: (course: FinderCourse) => void;
  moveTo: (termId: string) => void;
}) {
  return (
    <>
      <DraftMenu
        label={t("courses.clashGroups.changeClass")}
        busy={busy}
        items={move.classes.map(({ course, clashes }) => ({
          key: course.id,
          text: classLabel(course),
          clashes,
          run: () => changeClass(course),
        }))}
      />
      <DraftMenu
        label={t("courses.clashGroups.moveTo")}
        busy={busy}
        items={move.targets.map(({ termId, clashes }) => ({
          key: termId,
          text: termLabel(termId),
          clashes,
          run: () => moveTo(termId),
        }))}
      />
    </>
  );
}

/** What can be done with a draft of the quarter on screen: one row at the
 * panel's foot. */
type DraftActions = {
  /** Its other classes and the years it can move to; none until read. */
  move?: PlanMove;
  state: PlanState;
  busy: boolean;
  /** The year's plan is read, so choosing can name what it sets aside. */
  canChoose: boolean;
  changeClass: (course: FinderCourse) => void;
  moveTo: (termId: string) => void;
  mark: (state: PlanState) => void;
  remove: () => void;
};

/**
 * A timetable course. Removing lives only here, at the bottom, so it always
 * takes two clicks.
 */
export function CoursePanel({
  course,
  readOnly,
  close,
  term,
  trial,
  adoptTrial,
  timetable,
  draft,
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
  /** The quarter on screen. */
  term: TermId;
  /** A draft planned from an earlier year's syllabus, as Core checks it
   * against its quarter's own. */
  trial?: TrialDraft | null;
  /** Takes this class of its own year for the trial: as it is when it
   * matches, at its new time when it changed. Absent when it cannot be
   * changed here. */
  adoptTrial?: (offering: FinderCourse) => void;
  timetable?: CourseTimetableControl | null;
  /** A draft of the quarter on screen; none for a course the school placed. */
  draft?: DraftActions;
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
  // A trial checked against its quarter's syllabus says how it compares, and
  // offers the year's class when there is one to take as it is now.
  const checked = trial && trial.check.kind !== "unpublished" && trial;
  const adoptable =
    checked &&
    (checked.check.kind === "matches" || checked.check.kind === "changed")
      ? checked.check.class
      : undefined;
  const trialNotice = checked && (
    <Alert
      tone={checked.needsChange ? "warn" : "accent"}
      role="status"
      className="plannerNotice"
    >
      <div>{trialText(checked)}</div>
      {adoptable && adoptTrial && (
        <Button size="xs" variant="light" onClick={() => adoptTrial(adoptable)}>
          {checked.check.kind === "matches"
            ? t("courses.trial.adopt")
            : t("courses.trial.useNewTime", {
                time: `${adoptable.quarters.join(" ")} ${scheduleText(adoptable)}`,
              })}
        </Button>
      )}
    </Alert>
  );
  const conflictNotice = conflicts.length > 0 && (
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
      subtitle={`${course.code} · ${termLabel(term)}`}
      color={course.color}
      close={close}
      notice={
        <>
          {trialNotice}
          {conflictNotice}
        </>
      }
      foot={
        !readOnly && (
          <>
            {draft && (
              <div className="coursePanelDraft">
                {draft.move && (
                  <DraftMoves
                    move={draft.move}
                    busy={draft.busy}
                    changeClass={draft.changeClass}
                    moveTo={draft.moveTo}
                  />
                )}
                <Tooltip
                  label={`${t("courses.candidateHint")} · ${t("courses.attendingHint")}`}
                >
                  <SegmentedControl
                    size="xs"
                    aria-label={t("courses.planState")}
                    disabled={draft.busy}
                    value={draft.state}
                    onChange={(state) => draft.mark(state as PlanState)}
                    data={PLAN_STATES.map(({ state, short }) => ({
                      value: state,
                      label: t(short),
                      disabled: state === "planned" && !draft.canChoose,
                    }))}
                  />
                </Tooltip>
                <Button
                  size="xs"
                  color="red"
                  variant="light"
                  disabled={draft.busy}
                  onClick={draft.remove}
                >
                  {t("courses.removeCoursePlan")}
                </Button>
              </div>
            )}
            {!course.meetings.length && (
              <Button variant="default" onClick={editIntensive}>
                {t("courses.intensiveDates")}
              </Button>
            )}
            <Button variant="default" onClick={edit}>
              {t("common.edit")}
            </Button>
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
          {trial && !checked && <small>{trialText(trial)}</small>}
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
      <SyllabusFrame url={detail?.syllabusUrl} />
    </PlanningPanel>
  );
}

/** A syllabus search result, with Add at the bottom. */
export function OfferingPanel({
  course,
  placed,
  clashes,
  readOnly,
  waiting,
  blocked,
  addTitle,
  close,
  add,
}: {
  course: FinderCourse;
  placed: boolean;
  /** What Add would put it beside. */
  clashes: FinderClash[];
  readOnly: boolean;
  /** The results it came from are another quarter's, until this one's come. */
  waiting: boolean;
  /** Why it is not added, as the search says. */
  blocked?: string;
  /** Tooltip for Add when it adds to another year. */
  addTitle?: string;
  close: () => void;
  add: () => void;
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
            {!placed && (blocked || clashes.length > 0) && (
              <span className="coursePanelNote">
                {blocked ?? clashText(clashes)}
              </span>
            )}
            <Button
              disabled={placed || waiting || Boolean(blocked)}
              title={addTitle}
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
        <dd>{times || "—"}</dd>
        <dt>{t("courses.instructor")}</dt>
        <dd>{course.instructors.join(" / ") || "—"}</dd>
        <dt>{t("courses.credits")}</dt>
        <dd>{creditText(course.credits, t)}</dd>
        <dt>{t("courses.format")}</dt>
        <dd>{course.format.kinds.join(" / ") || "—"}</dd>
      </dl>
      <SyllabusFrame url={course.syllabusUrl} />
    </PlanningPanel>
  );
}
