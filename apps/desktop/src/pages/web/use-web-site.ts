import { useEffect, useRef, useState, type RefObject } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import { useAppModalOpen } from '@app/components/ui/modal-state'
import { boundsOf, followBounds, useSchoolWebPage } from '@app/features/school-web'
import {
  SCHOOL_START_URLS,
  type SchoolSite,
  type SchoolWebEntry,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { siteName } from '@app/lib/school-sites'
import { schoolWebExit } from '@app/platform/school-web-exit'
import {
  dropSchoolWebRequest,
  requestedSchoolWeb,
} from '@app/platform/school-web-request'
import type { WebRequest } from '@app/stores/web-request'

/** This page's id as a presenter of the school views (`SchoolWebEntry`). */
const SURFACE = 'web'
/** The site shown last: view state this device keeps outside Core, like the
 * phones' own (slotledger k3s0kr). */
const ACTIVE_SITE = 'isct-companion-active-school-site'

const lastSite = (): SchoolSite => {
  const saved = localStorage.getItem(ACTIVE_SITE)
  return saved && saved in siteName ? (saved as SchoolSite) : 'science-portal'
}

const normalizeAddress = (raw: string) => {
  const trimmed = raw.trim()
  if (!trimmed) throw new Error(t('web.enterASchoolURL'))
  const url = new URL(
    /^[a-z][a-z\d+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`
  )
  if (url.protocol !== 'https:' && url.protocol !== 'http:')
    throw new Error(t('web.enterAnHTTPOrHTTPS'))
  return url.toString()
}

interface WebSiteOptions {
  request: WebRequest | null
  /** This build shows the school's pages inside the app. */
  embedded: boolean
  /** False while another page is shown; the page stays mounted. */
  active: boolean
  zoom: number
  /** What the native view covers. */
  host: RefObject<HTMLElement | null>
}

/** The school site the Web page shows: which one, its address, how opening it
 * goes, and what opens another. */
export function useWebSite({ request, embedded, active, zoom, host }: WebSiteOptions) {
  const [site, setSite] = useState<SchoolSite>(() =>
    request ? 'science-lms' : lastSite()
  )
  const initialUrl = request?.url ?? SCHOOL_START_URLS[site]
  /** Progress while the page opens; a failure shows above the page. */
  const [status, setStatus] = useState('')
  const [failure, setFailure] = useState<{ text: string; retry: boolean }>()
  /** Bumped by Retry: opens the site again. */
  const [attempt, setAttempt] = useState(0)
  /** The address outside the embedded view (before the build says it has one). */
  const [currentUrl, setCurrentUrl] = useState(initialUrl)
  /** What the address field holds; the page's own moves leave it alone while
   * the person types there. */
  const [address, setAddress] = useState(initialUrl)
  const editingAddress = useRef(false)
  const openedRequest = useRef<string | undefined>(undefined)
  const requestKey = request ? JSON.stringify([request.url, request.at]) : undefined
  const modalOpen = useAppModalOpen()
  const page = useSchoolWebPage(embedded ? site : undefined)
  const shownUrl = page?.url
  const failed = (error: unknown) => setFailure({ text: errorText(error), retry: true })

  useEffect(() => {
    if (!embedded) return
    void desktopBridge.configureSchoolWebPolicy({
      restoreAcrossRestarts: true,
      idleMinutes: 10,
    })
  }, [embedded])

  useEffect(() => {
    if (shownUrl && !editingAddress.current) setAddress(shownUrl)
  }, [shownUrl])

  // The native view draws above every HTML overlay, so it leaves while a
  // dialog is open and comes back to the same page after it.
  useEffect(() => {
    if (!embedded || !active || modalOpen) return
    const target =
      request && openedRequest.current !== requestKey ? request.url : undefined
    // Settings asks for a site while this page is kept alive.
    const asked = target ? undefined : requestedSchoolWeb()
    if (asked && asked.site !== site) {
      setSite(asked.site)
      return
    }
    let cancelled = false
    let stopFollowing: (() => void) | undefined
    const open = async () => {
      await schoolWebExit.settled()
      if (cancelled) return
      let entry: SchoolWebEntry = asked?.entry ?? { kind: 'resume' }
      if (target) {
        const resolved = await desktopBridge.resolveSchoolUrl(target, site)
        if (cancelled) return
        if (resolved.site !== site) return setSite(resolved.site)
        entry = { kind: 'go', url: resolved.url }
      }
      if (asked) dropSchoolWebRequest()
      const opened = await desktopBridge.openSchoolSite(
        site,
        boundsOf(host.current),
        SURFACE,
        entry
      )
      if (cancelled || !opened) return
      if (host.current) stopFollowing = followBounds(host.current)
      openedRequest.current = requestKey
      if (!editingAddress.current) setAddress(opened.url)
      setStatus('')
      await desktopBridge.setSchoolWebZoom(site, zoom)
    }
    setStatus(t('web.opening'))
    setFailure(undefined)
    open().catch((error) => {
      if (cancelled) return
      setStatus('')
      failed(error)
    })
    return () => {
      cancelled = true
      stopFollowing?.()
      void desktopBridge.leaveSchoolWeb(SURFACE).catch(failed)
    }
    // Site changes intentionally reuse the resident view and its shared session.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [site, embedded, active, requestKey, modalOpen, attempt])

  const goTo = (target: SchoolSite, url: string) =>
    desktopBridge.openSchoolSite(target, boundsOf(host.current), SURFACE, {
      kind: 'go',
      url,
    })

  /** Choosing the current site opens its start page, as on the phones: a
   * sign-out leaves the LMS view on the portal, which Reload would reopen.
   * Core closes the popups over the view first. */
  const choose = (next: SchoolSite) => {
    if (schoolWebExit.pending) return
    const start = SCHOOL_START_URLS[next]
    setAddress(start)
    if (next === site && embedded) {
      setFailure(undefined)
      void goTo(site, start).catch(failed)
      return
    }
    dropSchoolWebRequest()
    localStorage.setItem(ACTIVE_SITE, next)
    setCurrentUrl(start)
    setSite(next)
  }

  /** Shows the typed address in its own site's view, and chooses that site. */
  const openAddress = async () => {
    try {
      const { site: owner, url } = await desktopBridge.resolveSchoolUrl(
        normalizeAddress(address),
        site
      )
      setAddress(url)
      setStatus(t('web.opening'))
      setFailure(undefined)
      if (embedded && !(await desktopBridge.navigateSchoolWeb(owner, url)))
        await goTo(owner, url)
      if (owner !== site) {
        localStorage.setItem(ACTIVE_SITE, owner)
        setSite(owner)
      }
      setCurrentUrl(url)
      setStatus('')
    } catch (error) {
      setStatus('')
      setFailure({ text: errorText(error), retry: false })
    }
  }

  return {
    site,
    page,
    url: shownUrl || currentUrl || SCHOOL_START_URLS[site],
    address,
    setAddress,
    editingAddress,
    status,
    setStatus,
    failure,
    failed,
    retry: () => setAttempt((count) => count + 1),
    choose,
    openAddress,
  }
}
