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
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type { CourseEntry } from "../../features/lms";
import { Courses } from "./CoursesPage";
import { useRef, useState } from "react";
import type { QueryState } from "../../platform/view-query";
import type { workspaceActions } from "../../store/workspace";
import { CourseFinder } from "./CourseFinder";
import { AcademicSummary } from "./AcademicSummary";
import { CoursePanel, OfferingPanel } from "./CoursePanel";
import { ClashPanel } from "./ClashPanel";
import { RequiredCoursesDialog } from "./RequiredCoursesDialog";
import { PlanHistoryButtons } from "./PlanHistoryButtons";
import { TrialNotice } from "./TrialNotice";
import { Alert, ErrorBanner } from "../../components/ui";
import {
  PLAN_STATES,
  usePlanActions,
  useYearChoices,
  useYearPlan,
} from "./usePlan";
import { DAYS as FINDER_DAYS } from "../../lib/course-query";
import type { Block, BlockAction } from "../../components/timetable/timetable";
import type { Course, TermId } from "../../lib/model";
import type { PlanState, YearPlan } from "../../generated/persistence";
import { courseEditors } from "../../store/course-editors";
import { deleteOwnedCourse } from "./CourseEditors";
import { Trash2 } from "lucide-react";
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
  const finderTermCourses = workspaceView.courses;
  const yearPlan = useYearPlan(courseTerm, active);
  // A block and its menus come from two reads: its state from the quarter's,
  // its trial from the year's. What one edit changes shows in one render.
  const [view, planning, year] = useShownTogether(
    [workspaceView, cachedTimetable?.planning, yearPlan.value] as const,
    quarter.refreshing || !!yearPlan.refreshing,
  );
  const trials = year?.trials;
  // Choosing a draft sets the other classes of its course chosen in the
  // year aside (Core's `setsAside`). It waits for the year's plan as read
  // now: not while it loads or refreshes, nor once it failed (retried from
  // its notice).
  const yearNow = useRef(yearPlan);
  yearNow.current = yearPlan;
  const readNow = ({ pending, error, value }: QueryState<YearPlan>) =>
    pending || error ? undefined : value;
  const canChoose = readNow(yearPlan) !== undefined;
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
  // Only a draft of the quarter on screen changes here; the school keeps its
  // own courses.
  const isDraft = (courseId: string) =>
    !readOnly &&
    view.term === courseTerm &&
    view.placements[courseId]?.planState != null;
  const panelDraft = panelCourse && isDraft(panelCourse.id);
  const choices = useYearChoices(courseTerm, active && !!panelDraft).value;
  const panelMove = panelCourse && choices?.moves[panelCourse.id];
  const addRequiredCourses = async (rows: FinderRowView[]) => {
    await plan.addRequired(rows);
    // They land in every quarter; the clashes among them show in one list.
    setPanelCourseId(null);
    setClashesOpen(true);
  };
  const closePanel = (courseId: string) => () =>
    setPanelCourseId((shown) => (shown === courseId ? null : shown));
  /** Only a draft leaves the plan here. */
  const planRemoval = (courseId: string) =>
    isDraft(courseId)
      ? () => plan.remove(courseId, courseTerm, closePanel(courseId))
      : undefined;
  /** A course's right-click entries after its note's. The school's courses
   * have none. Every course the person made can be deleted: a draft leaves
   * the plan (with an Undo), a course made by hand is deleted once confirmed,
   * as from its editor. A draft also says what it is, the timetable's names
   * with the one it is now checked, and changes to another. */
  const courseActions = (block: Block): BlockAction[] => {
    const courseId = block.courseId ?? block.id;
    if (block.kind !== "course" || readOnly) return [];
    const placement = view.placements[courseId];
    const course = data.courses.find((item) => item.id === courseId);
    // A course made by hand goes whole, as its editor deletes it.
    const remove =
      course && placement?.owned
        ? () => void deleteMade(course)
        : planRemoval(courseId);
    const section = t("courses.planState");
    const states: BlockAction[] = isDraft(courseId)
      ? PLAN_STATES.map(({ state, short }) => ({
          label: t(short),
          section,
          current: state === placement?.planState,
          disabled: state === "planned" && !canChoose,
          run: () => void markDraft(courseId, block.title, state),
        }))
      : [];
    return remove
      ? [
          ...states,
          {
            label: t("common.delete"),
            icon: Trash2,
            danger: true,
            run: remove,
          },
        ]
      : states;
  };
  /** Gives a draft a state. Chosen, it keeps the other classes of its
   * course chosen in the year as candidates: the person confirms the ones
   * the year's plan names now, and is asked again if they changed while
   * asked. Core checks the same ones and does both in one step. */
  const markDraft = async (
    courseId: string,
    title: string,
    state: PlanState,
  ) => {
    if (state !== "planned") return plan.mark(courseId, title, state);
    const asideNow = () => {
      const year = readNow(yearNow.current);
      return year && (year.setsAside[courseId] ?? []);
    };
    for (let ids = asideNow(); ids;) {
      const names = ids
        .map((id) => data.courses.find((item) => item.id === id)?.title ?? id)
        .join(" / ");
      if (
        ids.length &&
        !(await confirmAction(
          t("courses.chooseInstead", { title, others: names }),
          t("courses.chooseThisClass"),
        ))
      )
        return;
      const now = asideNow();
      if (now?.join() === ids.join())
        return plan.mark(courseId, title, state, { ids, names });
      ids = now;
    }
    notify.info(t("courses.choiceWaits"));
  };
  /** Deletes a course made by hand, once the person confirms. */
  const deleteMade = async (course: Course) => {
    if (
      !(await confirmAction(
        t("courses.deleteTitleThisCannotBe", { title: course.title }),
        t("common.delete"),
      ))
    )
      return;
    try {
      await deleteOwnedCourse(academicIntentOrThrow, course);
      closePanel(course.id)();
    } catch (error) {
      notify.error(error);
    }
  };
  const showOnTimetable = async (course: Course, on: boolean) => {
    if (
      !on &&
      view.placements[course.id]?.timetable?.kind === "lms" &&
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
  const timetablePage = (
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
              close={() => setOfferingPanel(null)}
              add={() => {
                if (!opened?.row || offeringBlocked) return;
                void plan.add([opened.row]).catch(notify.error);
              }}
            />
          )
        }
        panel={
          panelCourse ? (
            <CoursePanel
              key={panelCourse.id}
              course={panelCourse}
              readOnly={readOnly}
              close={() => setPanelCourseId(null)}
              timetable={panelPlacement?.timetable}
              term={courseTerm}
              trial={trials?.[panelCourse.id]}
              adoptTrial={
                panelDraft
                  ? (offering) => {
                      const trial = trials?.[panelCourse.id];
                      const done = closePanel(panelCourse.id);
                      // Only a matching class is adopted as it is; one at a
                      // new time is the person's own class change.
                      if (trial?.check.kind === "matches")
                        plan.adopt(
                          [
                            {
                              courseId: panelCourse.id,
                              offeringId: offering.id,
                            },
                          ],
                          done,
                        );
                      else
                        plan.changeClass(
                          panelCourse.id,
                          panelCourse.title,
                          offering,
                          trial?.termId,
                          done,
                        );
                    }
                  : undefined
              }
              draft={
                panelDraft && panelPlacement?.planState
                  ? {
                      move: panelMove,
                      state: panelPlacement.planState,
                      busy: plan.busy,
                      changeClass: (course) =>
                        panelMove &&
                        plan.changeClass(
                          panelCourse.id,
                          panelCourse.title,
                          course,
                          panelMove.draftTerm,
                        ),
                      moveTo: (to) =>
                        panelMove &&
                        plan.moveTo(
                          panelCourse.id,
                          panelCourse.title,
                          panelMove,
                          to,
                          closePanel(panelCourse.id),
                        ),
                      canChoose,
                      mark: (state) =>
                        void markDraft(
                          panelCourse.id,
                          panelCourse.title,
                          state,
                        ),
                      remove: () =>
                        plan.remove(
                          panelCourse.id,
                          courseTerm,
                          closePanel(panelCourse.id),
                        ),
                    }
                  : undefined
              }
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
                openLecture(panelCourse.id, { term: courseTerm })
              }
              conflicts={(planning?.conflicts ?? []).filter(
                (conflict) => conflict.courseId === panelCourse.id,
              )}
              conflictRemoval={planRemoval}
              openCourse={(courseId) => setPanelCourseId(courseId)}
              findOtherTimes={() => {
                // Class groups share the code without the "-NN" class suffix.
                const key =
                  panelCourse.code.replace(/-\d+$/, "") || panelCourse.title;
                setPanelCourseId(null);
                setClashesOpen(false);
                finder.replace([key]);
                activateFinder();
              }}
            />
          ) : (
            clashesOpen && (
              <ClashPanel
                term={courseTerm}
                readOnly={readOnly}
                plan={plan}
                close={() => setClashesOpen(false)}
                openCourse={(courseId) => setPanelCourseId(courseId)}
              />
            )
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
        courseActions={courseActions}
        trials={trials}
        notice={
          <>
            <TrialNotice
              trials={trials}
              busy={plan.busy}
              adopt={readOnly ? undefined : (drafts) => plan.adopt(drafts)}
            />
            {yearPlan.error && (
              <ErrorBanner onRetry={yearPlan.retry} className="plannerNotice">
                {t("courses.yearPlanUnread", { reason: yearPlan.error })}
              </ErrorBanner>
            )}
            {!!year?.unreadable.length && (
              <Alert tone="warn" role="status" className="plannerNotice">
                {t("courses.unreadablePlans", {
                  count: year.unreadable.length,
                })}
              </Alert>
            )}
          </>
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
  return timetablePage;
}
