import { clearZoom } from "../components/timetable/course-zoom";
import {
  BookOpen,
  CalendarDays,
  Files,
  Globe,
  House,
  Info,
  SlidersHorizontal,
  Wrench,
} from "lucide-react";
import { CalendarView } from "../pages/today/CalendarView";
import {
  ResizableWorkspace,
  WorkspaceSidebarToggle,
} from "../components/ResizableWorkspace";
import { TitlebarNav } from "../components/TitleRow";
import { usePanelRef } from "react-resizable-panels";
import { refresh, syncAvailable } from "../platform/sync-intents";
import { WorkspaceDialogs } from "./WorkspaceDialogs";
import { useOpenHint } from "./useOpenHint";
import { useSync } from "../store/sync";
import { useAnimatedNavigate } from "./navigation";
import { SchoolStatusDot } from "./SchoolStatus";
import { useCoreLifecycle } from "./useCoreLifecycle";
import { useWorkspaceRuntime } from "./useWorkspaceRuntime";
import { useAppearance } from "./useAppearance";
import {
  useScheduleQuery,
  type WorkspaceOverview,
} from "../platform/core-query";
import { Notifications } from "../components/notifications/notifications";
import {
  createHashRouter,
  RouterProvider,
  useBlocker,
  useLocation,
  useMatch,
  useParams,
} from "react-router";
import {
  paths,
  routePatterns,
  parseRoute,
  routeRedirect,
  workspaceRoutes,
} from "./routes";
import { notify } from "../components/notifications/notify";
import {
  ErrorBanner,
  Tooltip,
  TooltipProvider,
  UiButton,
} from "../components/ui";
import { t, type MessageKey } from "../i18n";
import { useTranslation } from "react-i18next";
import { desktopBridge } from "../platform/native";
import { nativeOs } from "../platform/desktop-bridge";
import { railPageOrder, shortcutHint, shortcutPage } from "../lib/shortcuts";
import { hideNativeSchoolWeb } from "../platform/school-web-exit";
import { type Page, type Section } from "../lib/route-contract";
import { Today } from "../pages/today/TodayPage";
import type { CourseEntry } from "../features/lms";
import {
  LectureWorkspacePage,
  lectureOpenView,
} from "../pages/lectures/LectureWorkspacePage";
import { useCoursePlanningTerm } from "../pages/courses/useCoursePlanningTerm";
import { CoursePlanningPage } from "../pages/courses/CoursePlanningPage";
import { CourseEditors } from "../pages/courses/CourseEditors";
import { courseEditors } from "../store/course-editors";
import type { CustomDeadlineActions } from "../components/assignments/custom-deadlines";
import { Web } from "../pages/web/WebPage";
import { Settings } from "../pages/settings/SettingsPage";
import { saveVpnOnDemand } from "../store/vpn-settings";
import { vpnNoticeText } from "../lib/vpn-text";
import { About } from "../pages/about/AboutPage";
import { Tools } from "../pages/tools/ToolsPage";
import { PastExams } from "../pages/past-exams/PastExamsPage";
import { availableTools } from "../platform/available-tools";
import { useEffect, useMemo, useRef, useState } from "react";
import { workspaceActions, workspaceStore } from "../store/workspace";
import { useWorkspace } from "../store/useWorkspace";
import {
  detectPlatform,
  resolveCapabilities,
  type Platform,
} from "../platform/capabilities";
import { useSchoolSession } from "../platform/school-session";
import type {
  AnnouncementsView,
  SchoolProfileSession,
} from "../generated/persistence";
import { onWidgetRoute } from "../platform/widget-links";
import { performAction } from "../platform/actions";
import { listenForApplicationErrors } from "./application-errors";
import { PageErrorBoundary } from "./PageErrorBoundary";
import { KeptPage } from "./KeptPage";
import type { AcademicProfile, Assignment, TermId, Workspace } from "../lib/model";
import { useRecords } from "../platform/records";
import type { WorkspaceIntent } from "../lib/workspace-intents";

/** Credentials are saved and the school has not turned them down. */
/** The rail pages this build shows. */
const railPagesFor = (platform: Platform) =>
  pages.filter(
    (p) =>
      (p !== "tools" || availableTools(platform).length > 0) &&
      (p !== "pastExams" || desktopBridge !== undefined),
  );

const connectedSession = (session: SchoolProfileSession | undefined) =>
  session !== undefined &&
  session.state !== "not-configured" &&
  session.state !== "refused";

const pages = railPageOrder;
/** What the Undo toast says after a session's mark changed. */
const SESSION_MARKED: Record<
  "exam" | "quiz" | "cancelled" | "class",
  MessageKey
> = {
  exam: "app.markedExam",
  quiz: "app.markedQuiz",
  cancelled: "app.markedCancelled",
  class: "app.markedClass",
};
// Home orients (today and the week); Lectures is where a course is studied.
const icons: Record<Page, React.ReactElement> = {
  timetable: <CalendarDays aria-hidden strokeWidth={1.75} />,
  home: <House aria-hidden strokeWidth={1.75} />,
  lectures: <BookOpen aria-hidden strokeWidth={1.75} />,
  web: <Globe aria-hidden strokeWidth={1.75} />,
  tools: <Wrench aria-hidden strokeWidth={1.75} />,
  pastExams: <Files aria-hidden strokeWidth={1.75} />,
  settings: <SlidersHorizontal aria-hidden strokeWidth={1.75} />,
  about: <Info aria-hidden strokeWidth={1.75} />,
};

/** What the shell itself renders: course names and colours, the editors it
 * opens, sync and import state, and the school records its status line
 * shows. */
const SHELL_RECORDS = [
  "courses",
  "memberships",
  "events",
  "intensiveSchedules",
  "assignments",
  "gpaSummary",
  "importStatus",
  "syncStatus",
  "academicProfile",
  "lmsCourses",
] as const;

export function WorkspaceApp() {
  useTranslation();
  // Today folds away beside the calendar as the lecture list does.
  const todayPanel = usePanelRef();
  const [todayFolded, setTodayFolded] = useState(false);
  const scienceSession = useSchoolSession(desktopBridge, "science");
  const tokyoTechSession = useSchoolSession(desktopBridge, "tokyo-tech");
  // The shell reads only the records it renders itself; each page asks
  // Core for its own (`platform/records`).
  const storeReady = useWorkspace((state) => state.status === "ready");
  const storeError = useWorkspace((state) => state.error);
  const data = useRecords(SHELL_RECORDS, storeReady);
  const sourceData = data;
  const { value: announcements } = useScheduleQuery<AnnouncementsView>(
    { kind: "announcements" },
    Boolean(desktopBridge && sourceData),
  );
  const overview = useScheduleQuery<WorkspaceOverview>(
    { kind: "workspaceOverview", term: "" },
    Boolean(sourceData),
  );
  const [lectureRailHovered, setLectureRailHovered] = useState(false);
  // Today's "All assignments" asks Lecture Desk for the quarter's list.
  const [assignmentsRequest, setAssignmentsRequest] = useState<number>();
  const navigate = useAnimatedNavigate();
  const openAccounts = () => void navigate(paths.settings("accounts"));
  const widgetNavigate = useRef(navigate);
  useEffect(() => {
    widgetNavigate.current = navigate;
  }, [navigate]);
  useEffect(() => {
    if (!storeReady) return;
    return onWidgetRoute((route) => {
      switch (route.kind) {
        case "course":
          void widgetNavigate.current(paths.lectures(route.courseId));
          break;
        case "exam":
          void widgetNavigate.current(paths.exam(route.key, route.term));
          break;
        case "assignment":
          if (route.courseId) {
            void widgetNavigate.current(
              paths.lectures(route.courseId, route.id),
            );
            break;
          }
          setAssignmentsRequest(Date.now());
          void widgetNavigate.current(paths.lectures());
          break;
        case "assignments":
        case "unavailableAssignment":
          setAssignmentsRequest(Date.now());
          void widgetNavigate.current(paths.lectures());
          break;
        case "sync":
          void widgetNavigate.current(paths.settings("accounts"));
          break;
        case "unavailableCourse":
        case "timetable":
          void widgetNavigate.current(paths.timetable());
          break;
      }
    });
  }, [storeReady]);
  const location = useLocation();
  const params = useParams();
  const timetableMatch = useMatch(routePatterns.timetable);
  const lecturesMatch = useMatch(`${routePatterns.lectures}/*`);
  const webMatch = useMatch(`${routePatterns.web}/*`);
  const toolsMatch = useMatch(routePatterns.tools);
  const pastExamsMatch = useMatch(`${routePatterns.pastExams}/*`);
  const settingsMatch = useMatch(`${routePatterns.settings}/*`);
  const aboutMatch = useMatch(routePatterns.about);
  const page: Page = timetableMatch
    ? "timetable"
    : lecturesMatch
      ? "lectures"
      : webMatch
        ? "web"
        : toolsMatch
          ? "tools"
          : pastExamsMatch
            ? "pastExams"
            : settingsMatch
              ? "settings"
              : aboutMatch
                ? "about"
                : "home";
  const planningTerm = useCoursePlanningTerm(
    overview.value,
    page === "timetable",
  );
  useEffect(listenForApplicationErrors, []);
  // Campus VPN reminders come whichever page is open; the system
  // notification is worded in the UI language.
  useEffect(
    () =>
      desktopBridge?.onVpnNotice?.((notice) => {
        const [title, body] = vpnNoticeText(notice);
        void desktopBridge?.notify(title, body).catch(() => undefined);
        // Retrying cannot fix it; the next launch must not try again.
        if (notice.kind === "demandStopped") void saveVpnOnDemand(false);
      }),
    [],
  );
  const section = (params.section ?? "general") as Section;
  const [mountedPages, setMountedPages] = useState<Page[]>([page]);
  if (!mountedPages.includes(page)) setMountedPages([...mountedPages, page]);
  const pageRef = useRef<Page>(page);
  pageRef.current = page;
  // Switching pages returns to where each page was left (open lecture,
  // settings section); the course drawer query is not carried.
  const pageLocations = useRef<Partial<Record<Page, string>>>({});
  pageLocations.current[page] = location.pathname;
  // A course zoom stays paired while the course is shown, so back reverses
  // it; once a page other than the course has played its transition, it ends.
  useEffect(() => {
    if (page === "lectures") return;
    const timer = setTimeout(clearZoom, 400);
    return () => clearTimeout(timer);
  }, [page]);
  const pagePath = (next: Page) =>
    pageLocations.current[next] ?? paths.page(next);
  const [webContext, setWebContext] = useState<{
    page: "home" | "lectures";
    label: string;
    url: string;
    request: number;
  } | null>(null);
  // Hidden Activities keep their last route props so another page's params
  // cannot replace retained subpages. Visible navigation always reads the URL.
  const renderedRoutes = useRef({
    section,
    lectureEntry: null as CourseEntry | null,
    examEntry: null as { key: string; term: TermId; request: number } | null,
    pastExamCourse: null as { courseId: string; key: string } | null,
  });
  // Timing context and repeated entrances stay in history state, outside the URL.
  // Returning through the page's remembered URL carries no state; it resumes
  // the retained entrance rather than starting a new one.
  const lectureEntry = useMemo<CourseEntry | null>(() => {
    if (!params.courseId) return null;
    const retained = renderedRoutes.current.lectureEntry;
    return {
      ...location.state?.lectureContext,
      courseId: params.courseId,
      assignmentId: params.aid,
      request:
        location.state?.lectureRequest ??
        (retained?.courseId === params.courseId &&
        retained.assignmentId === params.aid
          ? retained.request
          : Date.now()),
    };
  }, [params.courseId, params.aid, location.state?.lectureRequest]);
  const examEntry = useMemo(() => {
    if (!params.examKey || !params.examTerm) return null;
    const retained = renderedRoutes.current.examEntry;
    return {
      key: params.examKey,
      term: params.examTerm as TermId,
      request:
        location.state?.lectureRequest ??
        (retained?.key === params.examKey && retained.term === params.examTerm
          ? retained.request
          : Date.now()),
    };
  }, [params.examKey, params.examTerm, location.state?.lectureRequest]);
  if (page === "settings") renderedRoutes.current.section = section;
  if (page === "lectures") {
    renderedRoutes.current.lectureEntry = lectureEntry;
    renderedRoutes.current.examEntry = examEntry;
  }
  if (page === "pastExams") {
    const courseId = params.examCourseId;
    const retained = renderedRoutes.current.pastExamCourse;
    renderedRoutes.current.pastExamCourse = courseId
      ? {
          courseId,
          key:
            retained?.courseId === courseId &&
            !location.state?.pastExamsShortcut
              ? retained.key
              : location.key,
        }
      : null;
  }
  const retainedLecture = renderedRoutes.current.lectureEntry;
  const pastExamCourse = renderedRoutes.current.pastExamCourse;
  const blocker = useBlocker(
    ({ nextLocation }) =>
      (page === "web" || (page === "lectures" && Boolean(params.courseId))) &&
      parseRoute(nextLocation.pathname).page !== page,
  );
  useEffect(() => {
    if (blocker.state !== "blocked") return;
    let cancelled = false;
    void hideNativeSchoolWeb()
      .then(() => {
        if (cancelled) return;
        if (page === "web") {
          void desktopBridge?.setKyomuGuide?.([]).catch(() => undefined);
        }
        blocker.proceed();
      })
      .catch((error) => {
        if (cancelled) return;
        notify.error(error);
        blocker.reset();
      });
    return () => {
      cancelled = true;
    };
  }, [blocker, page]);
  useEffect(() => {
    if (!sourceData) return;
    const target = routeRedirect(location.pathname + location.search, {
      courses: sourceData.courses,
    });
    if (target) void navigate(target, { replace: true });
  }, [location.pathname, location.search, sourceData?.courses, navigate]);
  const sync = useSync();
  useCoreLifecycle();
  const { schedulerState, nativeCapabilities, nativeCapabilitiesReady } =
    useWorkspaceRuntime(sourceData);
  const languageReady = useAppearance(data);
  useEffect(() => {
    if (storeError && sourceData)
      notify.error(storeError, () => void workspaceStore.reload());
  }, [storeError, Boolean(sourceData)]);
  useEffect(() => {
    if (pageRef.current !== "web" && !params.courseId)
      void hideNativeSchoolWeb().catch(notify.error);
  }, []);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const next = shortcutPage(e, nativeOs(), railPagesFor(detectPlatform()));
      if (!next) return;
      e.preventDefault();
      void navigate(pagePath(next));
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [navigate]);
  // Each visible view tells Core once; Core's open threshold decides what
  // is read. A page shown again sends its view again.
  useOpenHint(page === "home" ? { kind: "today" } : null);
  useOpenHint(lectureOpenView(page === "lectures", lectureEntry, sourceData));
  useOpenHint(page === "timetable" ? { kind: "timetable" } : null);
  useOpenHint(page === "timetable" ? { kind: "grades" } : null);
  const workspaceView = planningTerm.workspaceView;
  if (!data || !overview.value || !workspaceView || !languageReady)
    return (
      // Wordless until the workspace and its language are in: the language
      // is a workspace setting, so any text here could be the wrong one.
      <div className="loading" aria-busy={!storeError && !overview.error}>
        {(storeError || overview.error) && (
          <ErrorBanner
            onRetry={() =>
              storeError ? void workspaceStore.initialize() : overview.retry?.()
            }
          >
            {storeError ?? overview.error}
          </ErrorBanner>
        )}
      </div>
    );

  const update = (edit: (data: Workspace) => Workspace) => {
    // The settings pages render `data`: what they showed is the baseline.
    void workspaceActions.editSettings(data.settings, edit).catch(notify.error);
  };
  const platform = detectPlatform();
  const readOnly = platform === "browser-preview";
  const academicIntent = (intent: WorkspaceIntent) =>
    performAction("edit-academic-data", platform, () =>
      workspaceActions.mutate(intent),
    ).catch((error) => notify.error(error));
  const academicIntentOrThrow = (intent: WorkspaceIntent) =>
    performAction("edit-academic-data", platform, () =>
      workspaceActions.mutate(intent),
    );
  const saveAcademicProfile = (
    shown: AcademicProfile,
    edited: AcademicProfile,
  ) =>
    performAction("edit-calendar-advanced", platform, () =>
      workspaceActions.editAcademicProfile(shown, edited),
    );
  const caps = resolveCapabilities(
    platform,
    data.syncStatus.state === "idle" && Boolean(data.syncStatus.lastSyncedAt),
    data.settings.notifications.localPermission,
    {
      native: nativeCapabilities,
      background: { scheduler: schedulerState },
      noBackendPush: true,
    },
  );
  const navigation = {
    home: t("common.today"),
    timetable: t("common.timetable"),
    lectures: t("common.lectures"),
    web: t("common.web"),
    tools: t("common.tools"),
    pastExams: t("examShare.title"),
    settings: t("common.settings"),
    about: t("settings.main.about"),
  };
  const todayTerm = workspaceView.todayTerm;
  const openWeb = (url: string, from: "home" | "lectures" = "home") => {
    setWebContext({
      page: from,
      label: navigation[from],
      url,
      request: Date.now(),
    });
    void navigate(paths.web());
  };
  /** The person's own deadlines, which open their link in the built-in
   * browser and return to the page they came from. */
  const deadlineActions = (
    from: "home" | "lectures",
  ): CustomDeadlineActions | undefined =>
    readOnly
      ? undefined
      : {
          add: (courseId) => courseEditors.editDeadline({ courseId }),
          open: (url) => openWeb(url, from),
          edit: (assignment) => courseEditors.editDeadline({ assignment }),
          finish: (assignment) =>
            void academicIntentOrThrow({
              kind: "setCustomDeadlineDone",
              assignmentId: assignment.id,
              done: true,
            }).then(
              () =>
                notify.undoable(t("assignments.deadlineDone"), () =>
                  restoreDeadline(assignment),
                ),
              notify.error,
            ),
          setDone: (assignmentId, done) =>
            void academicIntentOrThrow({
              kind: "setCustomDeadlineDone",
              assignmentId,
              done,
            }).then(
              () =>
                done &&
                notify.undoable(
                  t("assignments.deadlineDone"),
                  () =>
                    void academicIntent({
                      kind: "setCustomDeadlineDone",
                      assignmentId,
                      done: false,
                    }),
                ),
              notify.error,
            ),
          remove: (assignment) =>
            void academicIntentOrThrow({
              kind: "deleteCustomDeadline",
              assignmentId: assignment.id,
            }).then(
              () =>
                notify.undoable(t("assignments.deadlineDeleted"), () =>
                  restoreDeadline(assignment),
                ),
              notify.error,
            ),
        };
  /** Undo for a deadline deleted or completed away: adds it again as it
   * read; it comes back not done. */
  const restoreDeadline = ({
    title,
    dueAt,
    courseId,
    courseCode,
    courseTitle,
    sourceUrl,
  }: Assignment) =>
    dueAt &&
    void academicIntent({
      kind: "saveCustomDeadline",
      title,
      dueAt,
      courseId: courseCode ? undefined : courseId || undefined,
      courseCode,
      courseTitle,
      url: sourceUrl,
    });
  /** Opens a lecture on Lecture Desk, optionally at one assignment. */
  const openLecture = (
    courseId: string,
    context?: Omit<CourseEntry, "courseId" | "request">,
  ) => {
    const { assignmentId, ...timing } = context ?? {};
    // Within Lecture Desk only the course pane enters (LectureDesk); the
    // list beside it stays still, and no zoom pairs with the new course.
    const within = page === "lectures";
    if (within) clearZoom();
    void navigate(paths.lectures(courseId, assignmentId), {
      state: { lectureRequest: Date.now(), lectureContext: timing },
      ...(within && { viewTransition: false }),
    });
  };
  const openPastExams = desktopBridge?.examShare
    ? (courseId: string) =>
        void navigate(paths.pastExams(courseId), {
          state: { pastExamsShortcut: true },
        })
    : undefined;
  const openExam = (key: string, term: string) => {
    void navigate(paths.exam(key, term), {
      state: { lectureRequest: Date.now() },
      ...(page === "lectures" && { viewTransition: false }),
    });
  };
  // Refresh buttons ask Core for a scope; progress and failures arrive in
  // the sync snapshot.
  const canSync = syncAvailable() && !readOnly;
  const navigatePage = (next: Page) => {
    if (next === "web") setWebContext(null);
    void navigate(pagePath(next));
  };

  const keep = (name: Page, node: React.ReactNode) =>
    mountedPages.includes(name) && (
      <KeptPage visible={page === name} key={name}>
        <PageErrorBoundary name={name}>{node}</PageErrorBoundary>
      </KeptPage>
    );
  const timetablePage = (
    <CoursePlanningPage
      quarter={planningTerm}
      active={page === "timetable"}
      locationKey={location.key}
      overview={overview.value}
      data={data}
      workspaceView={workspaceView}
      sync={sync}
      readOnly={readOnly}
      canSync={canSync}
      openWeb={openWeb}
      openPastExams={openPastExams}
      openLecture={openLecture}
      academicIntentOrThrow={academicIntentOrThrow}
    />
  );
  const lecturesPage = (
    <LectureWorkspacePage
      data={data}
      placements={workspaceView.placements}
      lectureRailHovered={lectureRailHovered}
      todayTerm={todayTerm}
      examEntry={renderedRoutes.current.examEntry}
      openExam={openExam}
      retainedLecture={retainedLecture}
      active={page === "lectures"}
      assignmentsRequest={assignmentsRequest}
      readOnly={readOnly}
      academicIntent={academicIntent}
      academicIntentOrThrow={academicIntentOrThrow}
      openLecture={openLecture}
      openAccounts={openAccounts}
      openPastExams={openPastExams}
      openWeb={(url) => openWeb(url, "lectures")}
      deadlines={deadlineActions("lectures")}
      schoolWebAvailable={nativeCapabilities?.schoolWeb === true}
      canSync={canSync}
      sync={sync}
    />
  );
  const showSchoolSetup =
    !readOnly &&
    !data.importStatus.timetableReviewedAt &&
    !data.courses.some((course) => !course.deletedAt) &&
    !connectedSession(tokyoTechSession);
  const todayToggle = (
    <WorkspaceSidebarToggle
      panel={todayPanel}
      collapsed={todayFolded}
      controls="home-today"
    />
  );
  const homePage = (
    <div
      className={`homePage${showSchoolSetup ? " needsSetup" : ""}`}
      data-sidebar-collapsed={todayFolded}
    >
      {showSchoolSetup && (
        // One line: the welcome sheet already offered this, so after
        // "Later" the page only keeps the way back to it.
        <aside
          className="homeSetup"
          aria-label={t("app.schoolAccountSetup")}
          title={t("app.connectTokyoTechForYour")}
        >
          <span>{t("app.connectYourSchoolAccounts")}</span>
          <UiButton
            className="textButton"
            onClick={() => void navigate(paths.settings("accounts"))}
          >
            {t("common.connectSchoolAccounts")} ›
          </UiButton>
        </aside>
      )}
      <ResizableWorkspace
        id="home"
        enabled
        firstSize={360}
        firstCollapsible
        firstPanelRef={todayPanel}
        onFirstCollapse={setTodayFolded}
        firstMin={240}
        firstMax="50%"
        secondMin="45%"
      >
        <div className="homeDay" id="home-today" inert={todayFolded}>
          <Today
            data={data}
            sidebar={todayFolded ? undefined : todayToggle}
            active={page === "home" && !todayFolded}
            announcements={announcements?.items}
            openExam={openExam}
            open={(courseId, _tab, context) => openLecture(courseId, context)}
            openEvent={
              readOnly
                ? undefined
                : (event) =>
                    courseEditors.editEvent({ event, term: event.termId })
            }
            openTask={(assignmentId) => {
              const assignment = data.assignments.find(
                (item) => item.id === assignmentId,
              );
              if (assignment)
                openLecture(assignment.courseId, { assignmentId });
            }}
            hideAssignment={(assignmentId) =>
              void academicIntentOrThrow({
                kind: "setAssignmentMark",
                assignmentId,
                hidden: true,
              }).then(
                () =>
                  notify.undoable(
                    t("today.assignmentHidden"),
                    () =>
                      void academicIntent({
                        kind: "setAssignmentMark",
                        assignmentId,
                        hidden: false,
                      }),
                  ),
                notify.error,
              )
            }
            deadlines={deadlineActions("home")}
            openAssignments={() => {
              setAssignmentsRequest(Date.now());
              void navigate(paths.lectures());
            }}
          />
        </div>
        <div className="homeWeek">
          <CalendarView
            data={data}
            titleStart={
              todayFolded ? <TitlebarNav sidebar={todayToggle} /> : undefined
            }
            mark={
              readOnly
                ? undefined
                : (block, as) =>
                    void workspaceActions
                      .mutate({ kind: "markSession", key: block.key, mark: as })
                      .then(
                        () =>
                          notify.undoable(
                            t(SESSION_MARKED[as]),
                            () =>
                              void workspaceActions
                                .mutate({
                                  kind: "undoMarkSession",
                                  key: block.key,
                                })
                                .catch(notify.error),
                          ),
                        notify.error,
                      )
            }
            open={(block) => {
              if (block.kind === "exam" && block.termId)
                openExam(block.key, block.termId);
              else if (block.kind === "course")
                openLecture(block.id, {
                  term: block.termId,
                  date: block.date,
                  startTime: block.startTime,
                  endTime: block.endTime,
                });
              else {
                const event = data.events.find((row) => row.id === block.id);
                if (event && !readOnly)
                  courseEditors.editEvent({ event, term: event.termId });
              }
            }}
          />
        </div>
      </ResizableWorkspace>
    </div>
  );
  const webPage = (
    <Web
      openAccounts={openAccounts}
      key={webContext?.url ?? "web"}
      active={page === "web"}
      platform={platform}
      notify={notify.info}
      schoolWebAvailable={nativeCapabilities?.schoolWeb === true}
      requestedUrl={webContext?.url}
      request={webContext?.request}
      returnLabel={webContext?.label}
      onReturn={
        webContext
          ? () => {
              const destination = webContext.page;
              setWebContext(null);
              void navigate(pagePath(destination));
            }
          : undefined
      }
    />
  );
  const aboutPage = <About data={data} update={update} />;
  const toolsPage = <Tools platform={platform} notify={notify.info} />;
  const settingsPage = (
    <Settings
      mutate={workspaceActions.mutate}
      platform={platform}
      update={update}
      saveAcademicProfile={saveAcademicProfile}
      caps={caps}
      capabilitiesReady={
        platform !== "native-desktop" || nativeCapabilitiesReady
      }
      section={renderedRoutes.current.section}
      setSection={(next) =>
        void navigate(paths.settings(next), { replace: true })
      }
      notify={notify.info}
      runScheduledTask={
        desktopBridge?.runScheduledTask
          ? async (task) => {
              // The run's record arrives as a `scheduler` change.
              return desktopBridge!.runScheduledTask(task.id);
            }
          : undefined
      }
      refreshReferences={syncAvailable()}
      showLoginPage={(site, options) => {
        sessionStorage.setItem("isct-companion-active-school-site", site);
        // An explicit entry is consumed on the next opening of this site.
        if (options) {
          const entry =
            "otpUsername" in options
              ? { kind: "otpSetup", username: options.otpUsername }
              : { kind: "unsigned" };
          sessionStorage.setItem(
            "isct-companion-school-entry",
            JSON.stringify(entry),
          );
        } else {
          sessionStorage.removeItem("isct-companion-school-entry");
        }
        void navigate(paths.web());
      }}
    />
  );
  const overlays = (
    <>
      <WorkspaceDialogs
        settings={data.settings}
        update={update}
        readOnly={readOnly}
        connected={
          connectedSession(scienceSession) || connectedSession(tokyoTechSession)
        }
        openAccounts={openAccounts}
        openAgents={() => void navigate(paths.settings("agent"))}
        openSync={() => void navigate(paths.settings("backup"))}
      />
      <CourseEditors
        data={data}
        workspaceView={workspaceView}
        academicIntentOrThrow={academicIntentOrThrow}
      />
    </>
  );
  const railPages = railPagesFor(platform);
  return (
    <div className="app" data-density={data.settings.density}>
      <aside className="rail">
        <nav aria-label={t("app.pages")}>
          {railPages.map((p) => (
            <Tooltip
              key={p}
              side="right"
              label={`${navigation[p]} (${shortcutHint(p, nativeOs())})`}
            >
              <UiButton
                className={page === p ? "active" : ""}
                onClick={() => navigatePage(p)}
                onPointerEnter={
                  p === "lectures"
                    ? () => setLectureRailHovered(true)
                    : undefined
                }
                onPointerLeave={
                  p === "lectures"
                    ? () => setLectureRailHovered(false)
                    : undefined
                }
                onFocus={
                  p === "lectures"
                    ? () => setLectureRailHovered(true)
                    : undefined
                }
                onBlur={
                  p === "lectures"
                    ? () => setLectureRailHovered(false)
                    : undefined
                }
              >
                {icons[p]}
                <span>{navigation[p]}</span>
              </UiButton>
            </Tooltip>
          ))}
        </nav>
        <div className="railUtilities">
          {(["settings", "about"] as const).map((p) => (
            <Tooltip
              key={p}
              side="right"
              label={
                shortcutHint(p, nativeOs())
                  ? `${navigation[p]} (${shortcutHint(p, nativeOs())})`
                  : navigation[p]
              }
            >
              <UiButton
                className={`railUtility${page === p ? " active" : ""}`}
                onClick={() => void navigate(pagePath(p))}
              >
                {icons[p]}
                <span>{navigation[p]}</span>
              </UiButton>
            </Tooltip>
          ))}
          <SchoolStatusDot
            scienceSession={scienceSession}
            tokyoTechSession={tokyoTechSession}
            snapshot={sync}
            locale={data.settings.locale}
            refresh={
              canSync ? () => refresh({ kind: "everything" }) : undefined
            }
          />
        </div>
      </aside>
      <main
        className={`workspaceMain${page === "home" ? " homeMain" : page === "timetable" ? " timetableMain" : page === "lectures" ? " lecturesMain" : page === "web" ? " webMain" : page === "settings" ? " settingsMain" : page === "about" ? " aboutMain" : ""}`}
      >
        {keep("lectures", lecturesPage)}
        {keep("home", homePage)}
        {keep("timetable", timetablePage)}
        {keep("web", webPage)}
        {keep("tools", toolsPage)}
        {keep(
          "pastExams",
          <PastExams
            key={pastExamCourse?.key}
            courseId={pastExamCourse?.courseId}
            active={page === "pastExams"}
          />,
        )}
        {keep("settings", settingsPage)}
        {keep("about", aboutPage)}
      </main>
      {overlays}
    </div>
  );
}

let defaultRouter: ReturnType<typeof createHashRouter> | undefined;
const getDefaultRouter = () => {
  if (defaultRouter) return defaultRouter;
  defaultRouter = createHashRouter(workspaceRoutes(WorkspaceApp));
  if (import.meta.env.ISCT_INTERACTION_TRACE) {
    const router = defaultRouter;
    void import("./interaction-trace").then(({ traceRouter }) =>
      traceRouter(router),
    );
  }
  return defaultRouter;
};

export default function App({
  router: providedRouter,
}: {
  router?: ReturnType<typeof createHashRouter>;
} = {}) {
  // Router construction installs history listeners; reuse it through StrictMode renders.
  const [router] = useState(() => providedRouter ?? getDefaultRouter());
  return (
    <TooltipProvider>
      <Notifications />
      <RouterProvider router={router} />
    </TooltipProvider>
  );
}
