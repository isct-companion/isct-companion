import {
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Globe,
  Minus,
  Plus,
  RotateCw,
  WandSparkles,
} from 'lucide-react'
import { useRef, type FormEvent } from 'react'
import { Button, EmptyState, Group, Stack, Tooltip } from '@mantine/core'
import { useLocalStorage } from '@mantine/hooks'
import { desktopBridge } from '@app/api/desktop-bridge'
import { useSchoolWebAvailable } from '@app/api/runtime-capabilities'
import { ExternalCue } from '@app/components/ExternalLink'
import { TitleRow } from '@app/components/TitleRow'
import { ErrorBanner, IconButton } from '@app/components/ui'
import {
  SchoolWebAccountCard,
  SchoolWebNavigation,
  SchoolWebNotices,
  SchoolWebPanel,
} from '@app/features/school-web'
import { t, type MessageKey } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import { openExternalUrl } from '@app/platform/external-url'
import { notify } from '@app/stores/notifications'
import { useWebRequest, webRequest, type WebRequest } from '@app/stores/web-request'
import { SiteTabs } from './SiteTabs'
import { useWebSite } from './use-web-site'
import { WebAddress } from './WebAddress'
import styles from './web.module.scss'

/** View state this device keeps outside Core, like the site shown last. */
const ZOOM = 'isct-companion-school-web-zoom'
const MIN_ZOOM = 0.5
const MAX_ZOOM = 2

const clampZoom = (value: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value))

const PAGE_NAME: Record<WebRequest['from'], MessageKey> = {
  timetable: 'common.timetable',
  lectures: 'common.lectures',
}

interface WebProps {
  /** False while another page is shown; the page stays mounted (keep alive). */
  active: boolean
  openPage: (page: WebRequest['from']) => void
}

/** The school's sites in the app. The shell remounts it for another requested
 * address. */
export function Web({ active, openPage }: WebProps) {
  const request = useWebRequest((state) => state.request)
  const embedded = useSchoolWebAvailable()
  const [storedZoom, storeZoom] = useLocalStorage<number>({
    key: ZOOM,
    getInitialValueInEffect: false,
  })
  const zoom = clampZoom(Number(storedZoom) || 1)
  const host = useRef<HTMLDivElement>(null)
  const web = useWebSite({ request, embedded, active, zoom, host })
  const { site, page, url, failure, failed, setStatus } = web
  const name = t(siteName[site])
  // Core sends a switch only when the site has styles, the app's look or the
  // person's own, and reloads the page when it turns.
  const pageStyles = embedded ? (page?.styles ?? null) : null

  const goBack = (from: WebRequest['from']) => {
    webRequest.clear()
    openPage(from)
  }
  const openTyped = (event: FormEvent) => {
    event.preventDefault()
    void web.openAddress()
  }
  const setZoom = (next: number) => {
    const value = Math.round(clampZoom(next) * 10) / 10
    storeZoom(value)
    if (embedded)
      void desktopBridge
        .setSchoolWebZoom(site, value)
        .catch(() => setStatus(t('web.zoomCouldNotBeChanged')))
  }
  const toggleStyles = () =>
    void desktopBridge
      .setSchoolPageStyles(site, !pageStyles)
      .catch(() => setStatus(t('web.siteStylesCouldNotBeChanged')))
  const openOutside = () =>
    void openExternalUrl(url).catch(() => notify.info(t('web.couldNotOpenTheSystem')))

  return (
    <Stack
      component="section"
      variant="column"
      gap={0}
      className={styles.webPage}
      aria-label={name}
    >
      {/* The school sites are tabs in the window's top row, as a browser's
          are; the page below takes the whole width. */}
      <TitleRow nav>
        <SiteTabs site={site} choose={web.choose} />
      </TitleRow>
      {/* The page's own tools, under the tabs. */}
      <Group component="form" variant="bar" onSubmit={openTyped}>
        {(request || embedded) && (
          <Group variant="tools">
            {request && (
              <IconButton
                variant="tool"
                label={t('web.backToPage', { page: t(PAGE_NAME[request.from]) })}
                onClick={() => goBack(request.from)}
              >
                <ArrowLeft />
              </IconButton>
            )}
            {embedded && (
              <SchoolWebNavigation
                site={site}
                page={page}
                icons={{
                  back: <ChevronLeft />,
                  forward: <ChevronRight />,
                  reload: <RotateCw />,
                }}
                onError={failed}
              />
            )}
          </Group>
        )}
        <WebAddress
          address={web.address}
          setAddress={web.setAddress}
          editing={web.editingAddress}
          encrypted={url.startsWith('https:')}
          status={web.status}
        />
        <PageZoom zoom={zoom} setZoom={setZoom} />
        {pageStyles !== null && (
          <IconButton
            variant="round"
            label={t(pageStyles ? 'web.turnOffSiteStyles' : 'web.turnOnSiteStyles')}
            aria-pressed={pageStyles}
            onClick={toggleStyles}
          >
            <WandSparkles />
          </IconButton>
        )}
        <IconButton
          variant="round"
          label={t('common.openInBrowser')}
          onClick={openOutside}
        >
          <ExternalLink />
        </IconButton>
        {embedded && <SchoolWebAccountCard site={site} page={page} onError={failed} />}
      </Group>
      {failure && (
        <ErrorBanner
          data-web-notice
          title={failure.text}
          onRetry={failure.retry ? web.retry : undefined}
        >
          {failure.text}
        </ErrorBanner>
      )}
      {embedded && <SchoolWebNotices site={site} page={page} onError={failed} />}
      <div className={styles.webHost} ref={host}>
        {embedded ? (
          <SchoolWebPanel site={site} page={page} onError={failed} />
        ) : (
          <EmptyState h="100%" icon={<Globe />} title={name}>
            <Button onClick={openOutside}>
              {t('web.openSite', { site: name })}
              <ExternalCue />
            </Button>
          </EmptyState>
        )}
      </div>
    </Stack>
  )
}

interface PageZoomProps {
  zoom: number
  setZoom: (zoom: number) => void
}

function PageZoom({ zoom, setZoom }: PageZoomProps) {
  return (
    <Group variant="tools" role="group" aria-label={t('web.pageZoom')}>
      <IconButton
        variant="tool"
        label={t('common.zoomOut')}
        disabled={zoom <= MIN_ZOOM}
        onClick={() => setZoom(zoom - 0.1)}
      >
        <Minus />
      </IconButton>
      <Tooltip label={t('web.resetZoom')}>
        <Button variant="tool" color="muted" onClick={() => setZoom(1)}>
          {Math.round(zoom * 100)}%
        </Button>
      </Tooltip>
      <IconButton
        variant="tool"
        label={t('common.zoomIn')}
        disabled={zoom >= MAX_ZOOM}
        onClick={() => setZoom(zoom + 0.1)}
      >
        <Plus />
      </IconButton>
    </Group>
  )
}
