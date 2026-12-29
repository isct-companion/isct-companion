// First: a page's own rules come after the shell's.
import styles from './shell.module.scss'
import { AppShell, Center } from '@mantine/core'
import { createHashRouter, RouterProvider } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useEffect, useState, type ReactNode } from 'react'
import { refresh } from '@app/api/sync-intents'
import { useOpenHint } from '@app/hooks/use-open-hint'
import { usePageNavigate } from '@app/features/navigation'
import { SettingsProvider } from '@app/stores/settings'
import { useScheduleQuery } from '@app/api/core-query'
import { Notifications } from '@app/components/notifications/notifications'
import { notify } from '@app/stores/notifications'
import { ErrorBanner } from '@app/components/ui'
import { desktopBridge } from '@app/api/desktop-bridge'
import type { Page } from '@app/lib/route-contract'
import { HomePage } from '@app/pages/today/HomePage'
import { LectureWorkspacePage } from '@app/pages/lectures/LectureWorkspacePage'
import { useCoursePlanningTerm } from '@app/pages/courses/use-course-planning-term'
import { CoursePlanningPage } from '@app/pages/courses/CoursePlanningPage'
import { SessionReviewDialog } from '@app/features/session-review/SessionReviewDialog'
import { CourseEditors } from '@app/pages/courses/CourseEditors'
import { Web } from '@app/pages/web/WebPage'
import { Settings } from '@app/pages/settings/SettingsPage'
import { About } from '@app/pages/about/AboutPage'
import { Tools } from '@app/pages/tools/ToolsPage'
import { Exams } from '@app/pages/exams/ExamsPage'
import { workspaceStore } from '@app/stores/workspace'
import { useWorkspace } from '@app/stores/use-workspace'
import { resolveCapabilities } from '@app/api/capabilities'
import { useRuntimeCapabilities } from '@app/api/runtime-capabilities'
import { useSchoolSession } from '@app/api/school-session'
import type { SchoolProfileSession } from '@app/generated/persistence'
import { KeptPage } from '@app/components/KeptPage'
import { useAppModalOpen } from '@app/components/ui/modal-state'
import { SharedRecordsProvider, useLoadSharedRecords } from '@app/stores/shared-records'
import { useWebRequest, webRequest } from '@app/stores/web-request'
import { WorkspaceDialogs } from './WorkspaceDialogs'
import { AppRail } from './AppRail'
import { useShellRoutes } from './use-shell-routes'
import { useWidgetRoutes } from './use-widget-routes'
import { SchoolStatusDot } from './SchoolStatus'
import { useCoreLifecycle } from './use-core-lifecycle'
import { useWorkspaceRuntime } from './use-workspace-runtime'
import { useAppearance } from './use-appearance'
import { workspaceRoutes } from './routes'
import { listenForApplicationErrors } from './application-errors'
import { PageErrorBoundary } from './PageErrorBoundary'
import { usePageShortcuts } from './use-page-shortcuts'
import { useVpnNotices } from './use-vpn-notices'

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
  const storeReady = useWorkspace((state) => state.status === 'ready')
  const storeError = useWorkspace((state) => state.error)
  const data = useLoadSharedRecords(storeReady)
  const overview = useScheduleQuery(
    { kind: 'workspaceOverview', term: '' },
    Boolean(data)
  )
  const [lectureRailHovered, setLectureRailHovered] = useState(false)
  const navigate = usePageNavigate()
  useWidgetRoutes(storeReady, navigate)
  const routes = useShellRoutes(navigate, data?.courses)
  const { page, location, kept, pagePath } = routes
  const planningTerm = useCoursePlanningTerm(overview.value, page === 'timetable')
  useEffect(listenForApplicationErrors, [])
  useVpnNotices()
  const requestedPage = useWebRequest((state) => state.request)
  useCoreLifecycle()
  useWorkspaceRuntime(data?.deviceId)
  const capabilities = useRuntimeCapabilities()
  const languageReady = useAppearance(data?.settings)
  const loaded = Boolean(data)
  useEffect(() => {
    if (storeError && loaded) notify.error(storeError, () => void workspaceStore.reload())
  }, [storeError, loaded])
  usePageShortcuts(navigate, pagePath)
  // Each visible view tells Core once; Core's open threshold decides what
  // is read. A page shown again sends its view again.
  useOpenHint(page === 'home' ? { kind: 'today' } : null)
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
    { native: capabilities.native, noBackendPush: true }
  )
  const todayTerm = workspaceView.todayTerm
  const navigatePage = (next: Page) => {
    if (next === 'web') webRequest.clear()
    void navigate(pagePath(next))
  }

  const keep = (name: Page, node: ReactNode) =>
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
      overview={workspaceView}
    />
  )
  const lecturesPage = (
    <LectureWorkspacePage
      active={page === 'lectures'}
      todayTerm={todayTerm}
      lecture={kept.lectureEntry}
      railHovered={lectureRailHovered}
    />
  )
  const showSchoolSetup =
    !data.importStatus.timetableReviewedAt &&
    !data.courses.length &&
    !connectedSession(tokyoTechSession)
  const homePage = <HomePage needsSetup={showSchoolSetup} />
  const webPage = (
    <Web
      key={requestedPage?.url ?? 'web'}
      active={page === 'web'}
      openPage={navigatePage}
    />
  )
  const aboutPage = <About />
  const toolsPage = <Tools />
  const settingsPage = (
    <Settings caps={caps} capabilitiesReady={capabilities.ready} section={kept.section} />
  )
  const overlays = (
    <>
      <WorkspaceDialogs
        connected={connectedSession(scienceSession) || connectedSession(tokyoTechSession)}
      />
      <CourseEditors overview={workspaceView} />
      <SessionReviewDialog />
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
                examEntry={kept.examEntry}
                examCourse={kept.pastExamCourse}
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

interface AppProps {
  router?: ReturnType<typeof createHashRouter>
}

export default function App({ router: providedRouter }: AppProps = {}) {
  // Router construction installs history listeners; reuse it through StrictMode renders.
  const [router] = useState(() => providedRouter ?? getDefaultRouter())
  return (
    <>
      <Notifications />
      <RouterProvider router={router} />
    </>
  )
}
