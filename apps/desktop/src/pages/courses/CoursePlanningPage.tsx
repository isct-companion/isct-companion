import { refresh } from "../../platform/sync-intents";
import { termQuarter, termYear } from "../../lib/academic";
import { pageProgress, runsFor } from "../../platform/sync";
import {
  scheduleQuery,
  type WorkspaceOverview,
} from "../../platform/core-query";
import { useFinder } from "./useFinder";
import { addBlock } from "./FinderParts";
import type { FinderRowView } from "../../platform/finder-query";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type { CourseEntry } from "../../features/lms";
import { Courses } from "./CoursesPage";
import { useState } from "react";
import type { workspaceActions } from "../../store/workspace";
import { CourseFinder } from "./CourseFinder";
import { AcademicSummary } from "./AcademicSummary";
import { OfferingPanel } from "./CoursePanel";
import { PlannerNotices } from "./PlannerNotices";
import { PlannerSidePanel } from "./PlannerSidePanel";
import { RequiredCoursesDialog } from "./RequiredCoursesDialog";
import { PlanHistoryButtons } from "./PlanHistoryButtons";
import { usePlanActions, useYearChoices, useYearPlan } from "./usePlan";
import { useDraftActions } from "./useDraftActions";
import { DAYS as FINDER_DAYS } from "../../lib/course-query";
import type { Course, TermId } from "../../lib/model";
import { courseEditors } from "../../store/course-editors";
import { useOpenHint } from "../../app/useOpenHint";
import type { useCoursePlanningTerm } from "./useCoursePlanningTerm";
import { useRecords, type ShellRecords } from "../../platform/records";
import { useShownTogether } from "../../platform/view-query";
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
  // The quarter the open course panels were opened in; another one closes them.
  const [finderTerm, setFinderTerm] = useState<TermId | null>(null);
  const finderCourseTerm = courseViewTerm ?? "2026-1Q";
  const finderYear = termYear(finderCourseTerm);
  // One search per visit: another quarter keeps it and swaps its quarter.
  const finderSession = locationKey;
  const termOverview = cachedTimetable?.overview ?? overview;
  const [activeFinderSession, setActiveFinderSession] = useState<string | null>(
    null,
  );
  const finderActive = activeFinderSession === finderSession;
  const activateFinder = () => setActiveFinderSession(finderSession);
  // A search result opened from the syllabus panel, shown over the
  // timetable; the finder asks Core about it with every page.
  const [offeringPanel, setOfferingPanel] = useState<FinderRowView | null>(
    null,
  );
  // The one finder owner: the search panel and the timetable's slot
  // highlight read the same Core request.
  const finder = useFinder({
    year: finderYear,
    term: finderCourseTerm,
    session: finderSession,
    enabled: Boolean(overview && active && finderActive),
    // The keys Core starts a search from, once its view is read.
    defaultKeys: termOverview?.defaultFinderKeys,
    opened: offeringPanel?.course.id,
  });
  // A course opened from the Courses timetable, shown over the syllabus panel.
  const [panelCourseId, setPanelCourseId] = useState<string | null>(null);
  // The year's clashes, over the syllabus panel and under a course opened
  // from them.
  const [clashesOpen, setClashesOpen] = useState(false);
  const [addingRequired, setAddingRequired] = useState(false);
  // Core's answer for the class open in the panel: its row as it stands
  // now, in the results or not. Until the finder has it for this quarter,
  // the panel shows the row as opened and adds nothing.
  const opened =
    offeringPanel && finder.opened?.id === offeringPanel.course.id
      ? finder.opened
      : undefined;
  const shownOffering = opened?.row ?? offeringPanel;
  const offeringBlocked =
    opened && offeringPanel ? addBlock(opened.row, offeringPanel) : undefined;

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
  const courseYear = termYear(courseTerm);
  // The year an add goes to, shared by the search and the syllabus panel.
  // Another year on screen, or another search, starts from the year on screen.
  const [target, setTarget] = useState({
    session: finderSession,
    shown: courseYear,
    year: courseYear,
  });
  if (target.session !== finderSession || target.shown !== courseYear)
    setTarget({ session: finderSession, shown: courseYear, year: courseYear });
  const targetYear = target.year;
  const setTargetYear = (year: number) =>
    setTarget((current) => ({ ...current, year }));
  const targetTerm = `${targetYear}-${termQuarter(courseTerm)}` as TermId;
  const finderTermCourses = workspaceView.courses;
  const yearPlan = useYearPlan(courseTerm, active);
  // A block and its menus come from two reads: its state from the quarter's,
  // its trial from the year's. What one edit changes shows in one render.
  const [view, planning, year] = useShownTogether(
    [workspaceView, cachedTimetable?.planning, yearPlan.value] as const,
    quarter.refreshing || !!yearPlan.refreshing,
  );
  const trials = year?.trials;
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
    if (clashesOpen) return setClashesOpen(false);
    const name = FINDER_DAYS[day - 1];
    if (name)
      pickFinderTime(`${name}${from}-${to}`, append, `${day}:${from}-${to}`);
  };
  // A result or course opened in one quarter is not the next one's.
  if (finderTerm !== courseTerm) {
    setFinderTerm(courseTerm);
    setPanelCourseId(null);
    setOfferingPanel(null);
  }
  const panelCourse = panelCourseId
    ? data.courses.find((c) => c.id === panelCourseId)
    : undefined;
  const panelPlacement = panelCourse
    ? view.placements[panelCourse.id]
    : undefined;
  const plan = usePlanActions(academicIntentOrThrow, courseTerm);
  const closePanel = (courseId: string) => () =>
    setPanelCourseId((shown) => (shown === courseId ? null : shown));
  const draftActions = useDraftActions({
    view,
    courses: data.courses,
    courseTerm,
    readOnly,
    yearPlan,
    plan,
    closePanel,
    clearPanel: () => setPanelCourseId(null),
    academicIntentOrThrow,
  });
  const panelDraft = panelCourse && draftActions.isDraft(panelCourse.id);
  const choices = useYearChoices(courseTerm, active && !!panelDraft).value;
  const panelMove = panelCourse && choices?.moves[panelCourse.id];
  const addRequiredCourses = async (rows: FinderRowView[]) => {
    await plan.addRequired(rows);
    // They land in every quarter; the clashes among them show in one list.
    setPanelCourseId(null);
    setClashesOpen(true);
  };
  const findOtherTimes = (course: Course) => {
    // Class groups share the code without the "-NN" class suffix.
    const key = course.code.replace(/-\d+$/, "") || course.title;
    setPanelCourseId(null);
    setClashesOpen(false);
    finder.replace([key]);
    activateFinder();
  };
  const copyEvents = (from: TermId, term: TermId) =>
    academicIntentOrThrow({
      kind: "copyEvents",
      fromTermId: from,
      termId: term,
    });
  const refreshKyomu = () => refresh({ kind: "site", site: "kyomu" });
  /** Opens 教務Web registration with this quarter's timetable as a queue:
   * its registered and chosen courses, as Core picks them (not candidates,
   * nor classes sat in on). */
  const openRegistration = async (term: TermId) => {
    const quarter = termQuarter(term);
    const items = (
      await scheduleQuery<Course[]>({ kind: "registrationCourses", term })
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
  return (
    <div className="quarterPage">
      {" "}
      <Courses
        side={
          <CourseFinder
            key={finderSession}
            enabled={finderActive}
            activate={activateFinder}
            year={termYear(courseTerm)}
            term={courseTerm}
            // Credits are shown once, in the toolbar's summary.
            summary={`${finderTermCourses.length} ${t("course.status.onTimetable")}`}
            finder={finder}
            openCourse={(row) => {
              setPanelCourseId(null);
              setOfferingPanel(row);
            }}
            activeId={offeringPanel?.course.id}
            readOnly={readOnly}
            years={year?.years}
            targetYear={targetYear}
            setTargetYear={setTargetYear}
            targetTerm={targetTerm}
            add={plan.add}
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
              waiting={!opened}
              blocked={offeringBlocked}
              addTitle={
                targetYear !== courseYear
                  ? t("courses.finder.otherYearNote", { year: courseYear })
                  : undefined
              }
              close={() => setOfferingPanel(null)}
              add={() => {
                if (!opened?.row || offeringBlocked) return;
                void plan.add([opened.row], targetTerm).catch(notify.error);
              }}
            />
          )
        }
        panel={
          (panelCourse || clashesOpen) && (
            <PlannerSidePanel
              panelCourse={panelCourse}
              panelPlacement={panelPlacement}
              clashesOpen={clashesOpen}
              courseTerm={courseTerm}
              readOnly={readOnly}
              trials={trials}
              panelMove={panelMove}
              conflicts={
                panelCourse
                  ? (planning?.conflicts ?? []).filter(
                      (conflict) => conflict.courseId === panelCourse.id,
                    )
                  : []
              }
              plan={plan}
              draftActions={draftActions}
              closePanel={closePanel}
              clearCourse={() => setPanelCourseId(null)}
              openCourse={(courseId) => setPanelCourseId(courseId)}
              closeClashes={() => setClashesOpen(false)}
              openWeb={openWeb}
              openPastExams={openPastExams}
              openLecture={(courseId) =>
                openLecture(courseId, { term: courseTerm })
              }
              findOtherTimes={findOtherTimes}
            />
          )
        }
        currentTerm={currentTerm}
        term={courseTerm}
        overview={view}
        cachedPlanning={planning}
        // The search stays open and follows the quarter (`useFinder`).
        onSelectTerm={setPreviewTerm}
        readOnly={readOnly}
        mutate={async (intent) => {
          try {
            return await academicIntentOrThrow(intent);
          } catch (error) {
            if (intent.kind === "selectTerm")
              setPreviewTerm((term) => (term === intent.termId ? null : term));
            notify.error(error);
            throw error;
          }
        }}
        open={(courseId) => {
          setOfferingPanel(null);
          setPanelCourseId(courseId);
        }}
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
        activeSlots={finder.slots}
        onIntensive={(append) => pickFinderTime("集中", append)}
        intensiveActive={finder.keys.includes("集中")}
        addTerm={() => courseEditors.addTerm(true)}
        addRequired={() => setAddingRequired(true)}
        courseActions={draftActions.courseActions}
        trials={trials}
        notice={
          <PlannerNotices
            trials={trials}
            busy={plan.busy}
            adopt={readOnly ? undefined : (drafts) => plan.adopt(drafts)}
            yearPlanError={yearPlan.error}
            retryYearPlan={yearPlan.retry}
            unreadableCount={year?.unreadable.length ?? 0}
          />
        }
        history={
          <PlanHistoryButtons active={active} mutate={academicIntentOrThrow} />
        }
        openClashes={() => {
          setPanelCourseId(null);
          setClashesOpen(true);
        }}
        refreshSchedule={
          canSync ? () => refresh({ kind: "timetable" }) : undefined
        }
        pullProgress={timetableProgress}
        register={
          desktopBridge?.setKyomuGuide
            ? (term) => void openRegistration(term)
            : undefined
        }
        academic={
          <AcademicSummary
            summaries={data.gpaSummary}
            termCredits={view.termCredits}
            term={courseTerm}
            year={year?.quarters}
            attending={year?.attending}
            unpaired={year?.unpaired}
            availability={pageAvailability?.["kyomu:gpa"]}
            progress={kyomuProgress}
            refresh={canSync ? refreshKyomu : undefined}
            openOfficial={() => openWeb(KYOMU_GPA)}
          />
        }
      />
      {addingRequired && (
        <RequiredCoursesDialog
          term={courseTerm}
          close={() => setAddingRequired(false)}
          add={addRequiredCourses}
          changeClass={plan.changeClass}
          openWeb={openWeb}
        />
      )}
    </div>
  );
}
