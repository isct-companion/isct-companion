import { AppShell, Center } from '@mantine/core'
// First: a page's own rules come after the shell's.
import styles from './shell.module.scss'
import { refresh } from '@app/api/sync-intents'
import { WorkspaceDialogs } from './WorkspaceDialogs'
import { AppRail, railPages } from './AppRail'
import { useOpenHint } from '@app/hooks/use-open-hint'
import { useShellRoutes } from './use-shell-routes'
import { useWidgetRoutes } from './use-widget-routes'
import { useOpenPage, usePageNavigate } from '@app/features/navigation'
import { SettingsProvider } from '@app/stores/settings'
import { SchoolStatusDot } from './SchoolStatus'
import { useCoreLifecycle } from './use-core-lifecycle'
import { useWorkspaceRuntime } from './use-workspace-runtime'
import { useAppearance } from './use-appearance'
import { useScheduleQuery } from '@app/api/core-query'
import { Notifications } from '@app/components/notifications/notifications'
import { createHashRouter, RouterProvider } from 'react-router'
import { paths } from '@app/lib/paths'
import { workspaceRoutes } from './routes'
import { notify } from '@app/stores/notifications'
import { ErrorBanner } from '@app/components/ui'
import { t } from '@app/i18n'
import { useTranslation } from 'react-i18next'
import { desktopBridge } from '@app/api/desktop-bridge'
import { nativeOs } from '@app/api/desktop-bridge'
import { shortcutPage } from '@app/platform/shortcuts'
import { type Page } from '@app/lib/route-contract'
import { HomePage } from '@app/pages/today/HomePage'
import {
  LectureWorkspacePage,
  lectureOpenView,
} from '@app/pages/lectures/LectureWorkspacePage'
import { useCoursePlanningTerm } from '@app/pages/courses/use-course-planning-term'
import { CoursePlanningPage } from '@app/pages/courses/CoursePlanningPage'
import { CourseEditors } from '@app/pages/courses/CourseEditors'
import { Web } from '@app/pages/web/WebPage'
import { Settings } from '@app/pages/settings/SettingsPage'
import { saveVpnOnDemand } from '@app/stores/vpn-settings'
import { vpnNoticeText } from '@app/features/campus-vpn/vpn-text'
import { About } from '@app/pages/about/AboutPage'
import { Tools } from '@app/pages/tools/ToolsPage'
import { Exams } from '@app/pages/exams/ExamsPage'
import { useEffect, useState } from 'react'
import { workspaceStore } from '@app/stores/workspace'
import { useWorkspace } from '@app/stores/use-workspace'
import { resolveCapabilities } from '@app/api/capabilities'
import { useSchoolSession } from '@app/api/school-session'
import type { SchoolProfileSession } from '@app/generated/persistence'
import { listenForApplicationErrors } from './application-errors'
import { PageErrorBoundary } from './PageErrorBoundary'
import { KeptPage } from '@app/components/KeptPage'
import { useAppModalOpen } from '@app/components/ui/modal-state'
import { SharedRecordsProvider, useLoadSharedRecords } from '@app/stores/shared-records'
import { useWebRequest, webRequest } from '@app/stores/web-request'

/** Credentials are saved and the school has not turned them down. */
const connectedSession = (session: SchoolProfileSession | undefined) =>
  session !== undefined &&
  session.state !== 'not-configured' &&
  session.state !== 'refused'

export function WorkspaceApp() {
  const dialogOpen = useAppModalOpen()
  useTranslation()
  const scienceSession = useSchoolSession(desktopBridge, 'science')
  const tokyoTechSession = useSchoolSession(desktopBridge, 'tokyo-tech')
  // The shell reads only the records it renders itself; each page asks
  // Core for its own (`api/records`).
  const storeReady = useWorkspace((state) => state.status === 'ready')
  const storeError = useWorkspace((state) => state.error)
  const data = useLoadSharedRecords(storeReady)
  const { value: announcements } = useScheduleQuery(
    { kind: 'announcements' },
    Boolean(data)
  )
  const overview = useScheduleQuery(
    { kind: 'workspaceOverview', term: '' },
    Boolean(data)
  )
  const [lectureRailHovered, setLectureRailHovered] = useState(false)
  // Today's "All assignments" asks Lecture Desk for the quarter's list.
  const [assignmentsRequest, setAssignmentsRequest] = useState<number>()
  const navigate = usePageNavigate()
  useWidgetRoutes(storeReady, navigate, setAssignmentsRequest)
  const { openLecture, openExam, openPastExams, openWeb } = useOpenPage()
  const routes = useShellRoutes(navigate, data?.courses)
  const { page, location, lectureEntry, kept, pagePath } = routes
  const planningTerm = useCoursePlanningTerm(overview.value, page === 'timetable')
  useEffect(listenForApplicationErrors, [])
  // Campus VPN reminders come whichever page is open; the system
  // notification is worded in the UI language.
  useEffect(
    () =>
      desktopBridge.onVpnNotice((notice) => {
        const [title, body] = vpnNoticeText(notice)
        void desktopBridge.notify(title, body).catch(() => undefined)
        // Retrying cannot fix it; the next launch must not try again.
        if (notice.kind === 'demandStopped') void saveVpnOnDemand(false)
      }),
    []
  )
  const requestedPage = useWebRequest((state) => state.request)
  useCoreLifecycle()
  const { nativeCapabilities, nativeCapabilitiesReady } = useWorkspaceRuntime(
    data?.deviceId
  )
  const languageReady = useAppearance(data?.settings)
  const loaded = Boolean(data)
  useEffect(() => {
    if (storeError && loaded) notify.error(storeError, () => void workspaceStore.reload())
  }, [storeError, loaded])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const next = shortcutPage(e, nativeOs(), railPages())
      if (!next) return
      e.preventDefault()
      void navigate(pagePath(next))
    }
    addEventListener('keydown', key)
    return () => removeEventListener('keydown', key)
  }, [navigate, pagePath])
  // Each visible view tells Core once; Core's open threshold decides what
  // is read. A page shown again sends its view again.
  useOpenHint(page === 'home' ? { kind: 'today' } : null)
  useOpenHint(lectureOpenView(page === 'lectures', lectureEntry, data))
  useOpenHint(page === 'timetable' ? { kind: 'timetable' } : null)
  useOpenHint(page === 'timetable' ? { kind: 'grades' } : null)
  const workspaceView = planningTerm.workspaceView
  if (!data || !overview.value || !workspaceView || !languageReady)
    return (
      // Wordless until the workspace and its language are in: the language
      // is a workspace setting, so any text here could be the wrong one.
      <Center h="100dvh" aria-busy={!storeError && !overview.error}>
        {(storeError || overview.error) && (
          <ErrorBanner
            onRetry={() =>
              storeError ? void workspaceStore.initialize() : overview.retry?.()
            }
          >
            {storeError ?? overview.error}
          </ErrorBanner>
        )}
      </Center>
    )

  const caps = resolveCapabilities(
    data.syncStatus.state === 'idle' && Boolean(data.syncStatus.lastSyncedAt),
    data.settings.notifications.localPermission,
    {
      native: nativeCapabilities,
      noBackendPush: true,
    }
  )
  const navigation = {
    home: t('common.today'),
    timetable: t('common.timetable'),
    lectures: t('common.lectures'),
    web: t('common.web'),
    tools: t('common.tools'),
    // Named for what people would not expect to find here; the exams
    // themselves also show on Today and in the timetable.
    pastExams: t('examShare.title'),
    settings: t('common.settings'),
    about: t('settings.main.about'),
  }
  const todayTerm = workspaceView.todayTerm
  const navigatePage = (next: Page) => {
    if (next === 'web') webRequest.clear()
    void navigate(pagePath(next))
  }

  const keep = (name: Page, node: React.ReactNode) =>
    routes.mountedPages.includes(name) && (
      <KeptPage visible={page === name} key={name}>
        <PageErrorBoundary name={name}>{node}</PageErrorBoundary>
      </KeptPage>
    )
  const timetablePage = (
    <CoursePlanningPage
      quarter={planningTerm}
      active={page === 'timetable'}
      locationKey={location.key}
      overview={overview.value}
      data={data}
      workspaceView={workspaceView}
      openWeb={openWeb}
      openPastExams={openPastExams}
      openLecture={openLecture}
    />
  )
  const lecturesPage = (
    <LectureWorkspacePage
      data={data}
      placements={workspaceView.placements}
      lectureRailHovered={lectureRailHovered}
      todayTerm={todayTerm}
      retainedLecture={kept.lectureEntry}
      active={page === 'lectures'}
      assignmentsRequest={assignmentsRequest}
      openLecture={openLecture}
      openPastExams={openPastExams}
      openWeb={(url) => openWeb(url, 'lectures')}
      schoolWebAvailable={nativeCapabilities?.schoolWeb === true}
    />
  )
  const showSchoolSetup =
    !data.importStatus.timetableReviewedAt &&
    !data.courses.length &&
    !connectedSession(tokyoTechSession)
  const homePage = (
    <HomePage
      data={data}
      active={page === 'home'}
      needsSetup={showSchoolSetup}
      announcements={announcements?.items}
      openLecture={openLecture}
      openExam={openExam}
      openAssignments={() => {
        setAssignmentsRequest(Date.now())
        void navigate(paths.lectures())
      }}
    />
  )
  const webPage = (
    <Web
      key={requestedPage?.url ?? 'web'}
      active={page === 'web'}
      schoolWebAvailable={nativeCapabilities?.schoolWeb === true}
      requestedUrl={requestedPage?.url}
      request={requestedPage?.at}
      returnLabel={requestedPage ? navigation[requestedPage.from] : undefined}
      onReturn={
        requestedPage
          ? () => {
              webRequest.clear()
              void navigate(pagePath(requestedPage.from))
            }
          : undefined
      }
    />
  )
  const aboutPage = <About />
  const toolsPage = <Tools />
  const settingsPage = (
    <Settings
      caps={caps}
      capabilitiesReady={nativeCapabilitiesReady}
      section={kept.section}
      setSection={(next) => void navigate(paths.settings(next), { replace: true })}
    />
  )
  const overlays = (
    <>
      <WorkspaceDialogs
        connected={connectedSession(scienceSession) || connectedSession(tokyoTechSession)}
      />
      <CourseEditors data={data} workspaceView={workspaceView} />
    </>
  )
  return (
    <SettingsProvider settings={data.settings}>
      <SharedRecordsProvider records={data}>
        <AppShell
          // At no window width does the rail give way: this app has no phone layout.
          navbar={{ width: 'var(--rail)', breakpoint: 0 }}
          withBorder={false}
          transitionDuration={0}
          data-density={data.settings.density}
        >
          <AppRail
            page={page}
            navigation={navigation}
            open={navigatePage}
            setLecturesHovered={setLectureRailHovered}
          >
            <SchoolStatusDot
              scienceSession={scienceSession}
              tokyoTechSession={tokyoTechSession}
              refresh={() => refresh({ kind: 'everything' })}
            />
          </AppRail>
          <AppShell.Main
            className={styles.workspaceMain}
            display="flex"
            pos="relative"
            h="100dvh"
            data-page-enters={routes.pageEnters || undefined}
            data-dialog-open={dialogOpen || undefined}
            data-page={page}
          >
            {keep('lectures', lecturesPage)}
            {keep('home', homePage)}
            {keep('timetable', timetablePage)}
            {keep('web', webPage)}
            {keep('tools', toolsPage)}
            {keep(
              'pastExams',
              <Exams
                active={page === 'pastExams'}
                term={todayTerm}
                examEntry={kept.examEntry}
                examCourse={kept.pastExamCourse}
                openExam={openExam}
                openLecture={openLecture}
              />
            )}
            {keep('settings', settingsPage)}
            {keep('about', aboutPage)}
          </AppShell.Main>
          {overlays}
        </AppShell>
      </SharedRecordsProvider>
    </SettingsProvider>
  )
}

let defaultRouter: ReturnType<typeof createHashRouter> | undefined
const getDefaultRouter = () => {
  if (defaultRouter) return defaultRouter
  defaultRouter = createHashRouter(workspaceRoutes(WorkspaceApp))
  if (import.meta.env.ISCT_INTERACTION_TRACE) {
    const router = defaultRouter
    void import('./interaction-trace').then(({ traceRouter }) => traceRouter(router))
  }
  return defaultRouter
}

export default function App({
  router: providedRouter,
}: {
  router?: ReturnType<typeof createHashRouter>
} = {}) {
  // Router construction installs history listeners; reuse it through StrictMode renders.
  const [router] = useState(() => providedRouter ?? getDefaultRouter())
  return (
    <>
      <Notifications />
      <RouterProvider router={router} />
    </>
  )
}
