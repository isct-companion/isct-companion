import { clearZoom } from "../components/timetable/course-zoom";
import { refresh, syncAvailable } from "../platform/sync-intents";
import { WorkspaceDialogs } from "./WorkspaceDialogs";
import { AppRail, railPagesFor } from "./AppRail";
import { useOpenHint } from "./useOpenHint";
import { useShellRoutes } from "./useShellRoutes";
import { useWidgetRoutes } from "./useWidgetRoutes";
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
import { createHashRouter, RouterProvider } from "react-router";
import { paths, workspaceRoutes } from "./routes";
import { notify } from "../components/notifications/notify";
import { ErrorBanner, TooltipProvider } from "../components/ui";
import { t } from "../i18n";
import { useTranslation } from "react-i18next";
import { desktopBridge } from "../platform/native";
import { nativeOs } from "../platform/desktop-bridge";
import { shortcutPage } from "../lib/shortcuts";
import { type Page } from "../lib/route-contract";
import { HomePage } from "../pages/today/HomePage";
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
import { useEffect, useState } from "react";
import { workspaceActions, workspaceStore } from "../store/workspace";
import { useWorkspace } from "../store/useWorkspace";
import { detectPlatform, resolveCapabilities } from "../platform/capabilities";
import { useSchoolSession } from "../platform/school-session";
import type {
  AnnouncementsView,
  SchoolProfileSession,
} from "../generated/persistence";
import { performAction } from "../platform/actions";
import { listenForApplicationErrors } from "./application-errors";
import { PageErrorBoundary } from "./PageErrorBoundary";
import { KeptPage } from "./KeptPage";
import type { AcademicProfile, Assignment, Workspace } from "../lib/model";
import { useRecords } from "../platform/records";
import type { WorkspaceIntent } from "../lib/workspace-intents";

/** Credentials are saved and the school has not turned them down. */
const connectedSession = (session: SchoolProfileSession | undefined) =>
  session !== undefined &&
  session.state !== "not-configured" &&
  session.state !== "refused";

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
  useWidgetRoutes(storeReady, navigate, setAssignmentsRequest);
  const routes = useShellRoutes(navigate, sourceData?.courses);
  const { page, location, lectureEntry, kept, pagePath } = routes;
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
  const [webContext, setWebContext] = useState<{
    page: "home" | "lectures";
    label: string;
    url: string;
    request: number;
  } | null>(null);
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
    routes.mountedPages.includes(name) && (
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
      examEntry={kept.examEntry}
      openExam={openExam}
      retainedLecture={kept.lectureEntry}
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
    !data.courses.length &&
    !connectedSession(tokyoTechSession);
  const homePage = (
    <HomePage
      data={data}
      active={page === "home"}
      readOnly={readOnly}
      needsSetup={showSchoolSetup}
      announcements={announcements?.items}
      openAccounts={openAccounts}
      openLecture={openLecture}
      openExam={openExam}
      openAssignments={() => {
        setAssignmentsRequest(Date.now());
        void navigate(paths.lectures());
      }}
      academicIntentOrThrow={academicIntentOrThrow}
      deadlines={deadlineActions("home")}
    />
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
      section={kept.section}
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
  return (
    <div className="app" data-density={data.settings.density}>
      <AppRail
        page={page}
        platform={platform}
        navigation={navigation}
        open={navigatePage}
        setLecturesHovered={setLectureRailHovered}
      >
        <SchoolStatusDot
          scienceSession={scienceSession}
          tokyoTechSession={tokyoTechSession}
          snapshot={sync}
          locale={data.settings.locale}
          refresh={canSync ? () => refresh({ kind: "everything" }) : undefined}
        />
      </AppRail>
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
            key={kept.pastExamCourse?.key}
            courseId={kept.pastExamCourse?.courseId}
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
