import { refresh } from "../../platform/sync-intents";
import { pageProgress, runsFor } from "../../platform/sync";
import {
  scheduleQuery,
  type WorkspaceOverview,
} from "../../platform/core-query";
import { useFinder } from "./useFinder";
import type { FinderRowView } from "../../platform/finder-query";
import { notify } from "../../components/notifications/notify";
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type { CourseEntry } from "../../features/lms";
import { Courses } from "./CoursesPage";
import { useState } from "react";
import type { workspaceActions } from "../../store/workspace";
import { CourseFinder } from "./CourseFinder";
import { AcademicSummary } from "./AcademicSummary";
import { QuarterRoster } from "./QuarterRoster";
import { CoursePanel, OfferingPanel } from "./CoursePanel";
import { DAYS as FINDER_DAYS, type FinderCourse } from "../../lib/course-query";
import type { Course, TermId } from "../../lib/model";
import { courseEditors } from "../../store/course-editors";
import { useOpenHint } from "../../app/useOpenHint";
import type { useCoursePlanningTerm } from "./useCoursePlanningTerm";
import { useRecords, type ShellRecords } from "../../platform/records";
import type { SyncSnapshot, SyncView } from "../../generated/persistence";

const KYOMU_REGISTRATION =
  "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/%E7%A7%91%E7%9B%AE%E7%94%B3%E5%91%8A/PID1_0.aspx";
const KYOMU_GPA =
  "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/%E6%88%90%E7%B8%BE%E9%96%B2%E8%A6%A7/PID2_7.aspx";

/** The Courses route: quarter planning, the one course finder, and the
 * course and offering panels. Its editors open through `courseEditors`. */
export function CoursePlanningPage({
  quarter,
  active,
  locationKey,
  overview,
  data,
  workspaceView,
  sync,
  readOnly,
  canSync,
  openWeb,
  openPastExams,
  openLecture,
  academicIntentOrThrow,
}: {
  quarter: ReturnType<typeof useCoursePlanningTerm>;
  active: boolean;
  locationKey: string;
  overview: WorkspaceOverview | undefined;
  data: ShellRecords;
  workspaceView: WorkspaceOverview;
  sync: SyncSnapshot;
  readOnly: boolean;
  canSync: boolean;
  openWeb: (url: string) => void;
  openPastExams?: (courseId: string) => void;
  openLecture: (
    courseId: string,
    context?: Omit<CourseEntry, "courseId" | "request">,
  ) => void;
  academicIntentOrThrow: typeof workspaceActions.mutate;
}) {
  const { courseViewTerm, cachedTimetable, setPreviewTerm } = quarter;
  // The quarter the finder's conditions were made for; switching quarters resets them.
  const [finderTerm, setFinderTerm] = useState<TermId | null>(null);
  const finderCourseTerm = courseViewTerm ?? "2026-1Q";
  const finderYear = Number(finderCourseTerm.slice(0, 4));
  const finderSession = JSON.stringify([locationKey, finderCourseTerm]);
  const [activeFinderSession, setActiveFinderSession] = useState<string | null>(
    null,
  );
  const finderActive = activeFinderSession === finderSession;
  const activateFinder = () => setActiveFinderSession(finderSession);
  // The one finder owner: the search panel and the timetable's slot
  // highlight read the same Core request.
  const finder = useFinder({
    year: finderYear,
    term: finderCourseTerm,
    session: finderSession,
    enabled: Boolean(overview && active && finderActive),
    defaultKeys:
      (cachedTimetable?.overview ?? overview)?.defaultFinderKeys ?? [],
  });
  // A course opened from the Courses timetable, shown over the syllabus panel.
  const [panelCourseId, setPanelCourseId] = useState<string | null>(null);
  // A search result opened from the syllabus panel, shown over the timetable.
  const [offeringPanel, setOfferingPanel] = useState<FinderRowView | null>(
    null,
  );
  // Shown as the finder has it now (a language change re-reads it); the row
  // as clicked only once it has left the results.
  const shownOffering =
    offeringPanel &&
    (finder.rows.find((row) => row.course.id === offeringPanel.course.id) ??
      offeringPanel);

  const finderView: SyncView | null =
    active && finderActive ? { kind: "finder", year: finderYear } : null;
  useOpenHint(finderView);

  // Read apart from the shell's records: a sync marks a page read every
  // few seconds, which must not read every course again.
  const pageAvailability = useRecords(["pageAvailability"])?.pageAvailability;
  // Pages only render Core's runs; the planner decides what is read.
  const kyomuProgress = pageProgress(runsFor(sync, ["kyomu"]));
  // 教務 pages share one run, so a registrations read shows with the others.
  const timetableProgress = pageProgress(
    runsFor(sync, ["lms.enrolment", "kyomu.page"]),
  );
  const currentTerm = workspaceView.currentTerm;
  const courseTerm = courseViewTerm ?? workspaceView.coursesTerm;
  const finderTermCourses = workspaceView.courses;
  const closeFinder = () => {
    finder.type("", false);
    setActiveFinderSession(null);
  };
  const openCoursePanel = (courseId: string) => {
    setOfferingPanel(null);
    setPanelCourseId(courseId);
  };
  const conflicts = cachedTimetable?.planning?.conflicts ?? [];
  const pickFinderTime = (key: string, append = false, slot?: string) => {
    activateFinder();
    finder.toggleTime(key, append, slot);
  };
  const toggleFinderSlot = (
    day: number,
    from: number,
    to: number,
    append: boolean,
  ) => {
    // With a course open on the right, an empty cell just closes it.
    if (panelCourseId) return setPanelCourseId(null);
    const name = FINDER_DAYS[day - 1];
    if (name)
      pickFinderTime(`${name}${from}-${to}`, append, `${day}:${from}-${to}`);
  };
  // Start from your own department; remove its pill to search every course of
  // the quarter being planned.
  if (finderTerm !== courseTerm) {
    setFinderTerm(courseTerm);
    setPanelCourseId(null);
    setOfferingPanel(null);
  }
  const panelCourse = panelCourseId
    ? data.courses.find((c) => c.id === panelCourseId)
    : undefined;
  const panelPlacement = panelCourse
    ? workspaceView.placements[panelCourse.id]
    : undefined;
  const termCredits = workspaceView.termCredits;
  const addFinderCourses = async (rows: FinderCourse[]) => {
    await academicIntentOrThrow({
      kind: "addCatalogCourses",
      offeringIds: rows.map((row) => row.id),
    });
  };
  const removePlan = async (courseId: string) => {
    try {
      await academicIntentOrThrow({
        kind: "removeCatalogPlans",
        courseIds: [courseId],
        termId: courseTerm,
      });
      setPanelCourseId((shown) => (shown === courseId ? null : shown));
    } catch (error) {
      notify.error(error);
    }
  };
  /** Only a draft leaves the plan here; the school keeps its own courses. */
  const planRemoval = (courseId: string) =>
    !readOnly &&
    workspaceView.term === courseTerm &&
    workspaceView.placements[courseId]?.canRemovePlan
      ? () => void removePlan(courseId)
      : undefined;
  const showOnTimetable = async (course: Course, on: boolean) => {
    if (
      !on &&
      workspaceView.placements[course.id]?.timetable?.kind === "lms" &&
      !(await confirmAction(
        t("courses.hideLmsTimetableTitle", { title: course.title }),
        t("courses.hideLmsTimetable"),
      ))
    )
      return;
    try {
      await academicIntentOrThrow({
        kind: "setCourseOnTimetable",
        courseId: course.id,
        onTimetable: on,
      });
      setPanelCourseId(null);
    } catch (error) {
      notify.error(error);
    }
  };

  const copyEvents = (from: TermId, term: TermId) =>
    academicIntentOrThrow({
      kind: "copyEvents",
      fromTermId: from,
      termId: term,
    });
  const refreshKyomu = () => refresh({ kind: "site", site: "kyomu" });
  /** Opens 教務Web registration with this quarter's timetable as a queue. */
  const openRegistration = async (term: TermId) => {
    const quarter = term.slice(5);
    const items = (
      await scheduleQuery<Course[]>({ kind: "scheduledCourses", term })
    )
      .filter((course) => course.code)
      .map((course) => {
        const meeting = course.meetings.find(
          (item) => item.days.length && item.periods.length,
        );
        const day = meeting?.days[0];
        return {
          offeringId: /^\d{9}$/.test(course.offeringId ?? "")
            ? course.offeringId!
            : "",
          code: course.code.slice(0, 32),
          title: course.title.slice(0, 200),
          day,
          slot:
            meeting && day
              ? `${quarter} ${FINDER_DAYS[day - 1]}${Math.min(...meeting.periods)}-${Math.max(...meeting.periods)}`
              : `${quarter} ${t("timetable.intensiveUnscheduled")}`,
        };
      })
      .slice(0, 40);
    try {
      await desktopBridge?.setKyomuGuide?.(items);
    } catch (error) {
      notify.error(error);
    }
    openWeb(KYOMU_REGISTRATION);
  };
  const timetablePage = (
    <div className="quarterPage">
      {" "}
      <Courses
        side={
          <CourseFinder
            key={finderSession}
            enabled={finderActive}
            activate={activateFinder}
            year={Number(courseTerm.slice(0, 4))}
            term={courseTerm}
            close={closeFinder}
            roster={{
              summary: `${t("courses.finder.countCourses", { count: finderTermCourses.length })} · ${t(
                // The school counts only what is registered with it, which
                // the courses listed can exceed.
                workspaceView.declaredCredits === termCredits
                  ? "courses.registeredCredits"
                  : "courses.creditTotal",
                { count: termCredits },
              )}`,
              tools: (
                <AcademicSummary
                  summaries={data.gpaSummary}
                  termCredits={termCredits}
                  availability={pageAvailability?.["kyomu:gpa"]}
                  progress={kyomuProgress}
                  refresh={canSync ? refreshKyomu : undefined}
                  openOfficial={() => openWeb(KYOMU_GPA)}
                />
              ),
              body: (
                <QuarterRoster
                  courses={finderTermCourses}
                  enrolledIds={workspaceView.enrolledCourseIds}
                  conflicts={conflicts}
                  open={openCoursePanel}
                  register={
                    desktopBridge?.setKyomuGuide && !readOnly
                      ? () => void openRegistration(courseTerm)
                      : undefined
                  }
                />
              ),
            }}
            finder={finder}
            openCourse={(row) => {
              setPanelCourseId(null);
              setOfferingPanel(row);
            }}
            activeId={offeringPanel?.course.id}
            readOnly={readOnly}
            add={addFinderCourses}
            undo={(rows) =>
              academicIntentOrThrow({
                kind: "undoCatalogCourses",
                offeringIds: rows.map((row) => row.id),
              })
            }
            manual={
              readOnly
                ? undefined
                : () => courseEditors.editCourse({ term: courseTerm })
            }
          />
        }
        leftPanel={
          shownOffering && (
            <OfferingPanel
              key={shownOffering.course.id}
              course={shownOffering.course}
              placed={finder.placedOfferingIds.has(shownOffering.course.id)}
              clashes={shownOffering.clashes}
              readOnly={readOnly}
              close={() => setOfferingPanel(null)}
              add={() => {
                void addFinderCourses([shownOffering.course]).catch(
                  notify.error,
                );
              }}
            />
          )
        }
        panel={
          panelCourse && (
            <CoursePanel
              key={panelCourse.id}
              course={panelCourse}
              readOnly={readOnly}
              close={() => setPanelCourseId(null)}
              timetable={panelPlacement?.timetable}
              removePlan={planRemoval(panelCourse.id)}
              showOnTimetable={(on) => void showOnTimetable(panelCourse, on)}
              edit={() =>
                courseEditors.editCourse({
                  course: panelCourse,
                  term: courseTerm,
                })
              }
              editIntensive={() => courseEditors.editIntensive(panelCourse.id)}
              openWeb={(url) => openWeb(url)}
              openPastExams={
                openPastExams && (() => openPastExams(panelCourse.id))
              }
              openLecture={() =>
                openLecture(panelCourse.id, { term: panelCourse.termId })
              }
              conflicts={conflicts.filter(
                (conflict) => conflict.courseId === panelCourse.id,
              )}
              conflictRemoval={planRemoval}
              openCourse={(courseId) => setPanelCourseId(courseId)}
              findOtherTimes={() => {
                // Class groups share the code without the "-NN" class suffix.
                const key =
                  panelCourse.code.replace(/-\d+$/, "") || panelCourse.title;
                setPanelCourseId(null);
                finder.replace([key]);
                activateFinder();
              }}
            />
          )
        }
        currentTerm={currentTerm}
        term={courseTerm}
        overview={workspaceView}
        cachedPlanning={cachedTimetable?.planning}
        onSelectTerm={(term) => {
          setPreviewTerm(term);
          setActiveFinderSession(null);
        }}
        readOnly={readOnly}
        mutate={async (intent) => {
          if (intent.kind === "selectTerm") setActiveFinderSession(null);
          try {
            return await academicIntentOrThrow(intent);
          } catch (error) {
            if (intent.kind === "selectTerm")
              setPreviewTerm((term) => (term === intent.termId ? null : term));
            notify.error(error);
            throw error;
          }
        }}
        open={openCoursePanel}
        openEvent={(event, term, slot) =>
          !readOnly && courseEditors.editEvent({ event, term, slot })
        }
        copyEvents={
          readOnly
            ? undefined
            : (from, term) =>
                copyEvents(from, term).then(
                  () => notify.info(t("app.weeklyEventsCopied")),
                  notify.error,
                )
        }
        onSlot={toggleFinderSlot}
        activeSlots={finderActive ? finder.slots : undefined}
        onIntensive={(append) => pickFinderTime("集中", append)}
        intensiveActive={finderActive && finder.keys.includes("集中")}
        addTerm={() => courseEditors.addTerm(true)}
        refreshSchedule={
          canSync ? () => refresh({ kind: "timetable" }) : undefined
        }
        pullProgress={timetableProgress}
      />
    </div>
  );
  return timetablePage;
}
