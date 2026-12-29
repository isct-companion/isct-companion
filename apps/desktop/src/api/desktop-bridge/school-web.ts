import type {
  SchoolDownloadEvent,
  SchoolOtpIntent,
  SchoolOtpStage,
  SchoolSite,
  SchoolWebEntry,
  SchoolWebPage,
} from '@app/generated/persistence'
import {
  isRecord,
  quietly,
  requireValid,
  subscribe,
  type BridgeCommands,
  type ListenNative,
} from './helpers'

/** A download outside a school view. */
export type DownloadEvent = Omit<SchoolDownloadEvent, 'site'>

type KyomuGuideItem = {
  offeringId: string
  code: string
  title: string
  day?: number
  slot: string
}
/** A one-time note about the page on screen: a reload was sent as GET. */
export type SchoolWebNotice = {
  site: SchoolSite
  kind: 'reopened'
  url: string
}

export type SchoolWebBounds = {
  x: number
  y: number
  width: number
  height: number
}

const OTP_STAGES = {
  'sign-in': true,
  checking: true,
  'setting-up': true,
  saving: true,
  complete: true,
  'account-mismatch': true,
  incomplete: true,
  unknown: true,
  'save-failed': true,
} satisfies Record<SchoolOtpStage, true>

const isTextOrNull = (value: unknown) => value === null || typeof value === 'string'
const isOtp = (otp: unknown) =>
  isRecord(otp) &&
  Number.isSafeInteger(otp.id) &&
  isTextOrNull(otp.owner) &&
  Object.hasOwn(OTP_STAGES, String(otp.stage))
const isPageNotice = (notice: unknown) =>
  isRecord(notice) && isTextOrNull(notice.url) && typeof notice.reason === 'string'
const isAccess = (access: unknown) =>
  isRecord(access) &&
  (access.kind === 'signing-in' ||
    (access.kind === 'problem' &&
      typeof access.problem === 'string' &&
      typeof access.title === 'string' &&
      isTextOrNull(access.time) &&
      isTextOrNull(access.action)))
const isSchoolWebPage = (page: unknown): page is SchoolWebPage =>
  isRecord(page) &&
  typeof page.site === 'string' &&
  Number.isSafeInteger(page.revision) &&
  isTextOrNull(page.url) &&
  Number.isSafeInteger(page.popups) &&
  typeof page.back === 'boolean' &&
  typeof page.forward === 'boolean' &&
  typeof page.signIn === 'boolean' &&
  typeof page.byHand === 'boolean' &&
  (page.styles === null || typeof page.styles === 'boolean') &&
  (page.otp === null || isOtp(page.otp)) &&
  (page.notice === null || isPageNotice(page.notice)) &&
  (page.access === null || isAccess(page.access))

export interface SchoolWebBridge {
  resolveSchoolUrl(
    url: string,
    site: SchoolSite
  ): Promise<{ site: SchoolSite; url: string }>
  /** Shows `site`'s view for `surface` (an id of the app page showing it).
   * Core adds the CSS and script the person allowed for the site. */
  openSchoolSite(
    site: SchoolSite,
    bounds: SchoolWebBounds | undefined,
    surface: string,
    entry: SchoolWebEntry
  ): Promise<{
    site: SchoolSite
    url: string
    phase: 'sessionRestored' | 'pageLoaded' | 'navigationDispatched'
  }>
  configureSchoolWebPolicy(policy: {
    restoreAcrossRestarts: boolean
    idleMinutes: number
  }): Promise<boolean>
  /** Position the embedded school webview over a region of the main window (logical px). */
  setSchoolWebBounds(bounds: SchoolWebBounds): Promise<boolean>
  /** Release this surface if it still presents the site. */
  leaveSchoolWeb(surface: string): Promise<boolean>
  /** Hide every embedded school webview when a native route takes the window. */
  hideSchoolWeb(): Promise<boolean>
  reloadSchoolWeb(site: SchoolSite): Promise<boolean>
  schoolOtpIntent(id: number, intent: SchoolOtpIntent): Promise<boolean>
  /** "Cancel, I'll sign in myself" while Core signs the view in. */
  cancelSchoolWebSignIn(site: SchoolSite): Promise<boolean>
  navigateSchoolWeb(site: SchoolSite, url: string): Promise<boolean>
  /** Back through the engine's history of the view or the popup in front;
   * Core keeps it from sending a form again. */
  schoolWebBack(site: SchoolSite): Promise<boolean>
  schoolWebForward(site: SchoolSite): Promise<boolean>
  /** Closes the popup in front of the site's view; false when none is open. */
  closeSchoolWebPopup(site: SchoolSite): Promise<boolean>
  setSchoolWebZoom(site: SchoolSite, scale: number): Promise<boolean>
  /** The page the person sees of `site` now. */
  schoolWebPage(site: SchoolSite): Promise<SchoolWebPage>
  /** The page's styles switch: Core turns this device's styles for the
   * page's site on or off and reloads that site's open pages. */
  setSchoolPageStyles(site: SchoolSite, on: boolean): Promise<unknown>
  /** Every change of the page on screen. Resolves once the listener is
   * registered, so a snapshot read afterwards misses nothing. */
  onSchoolWebPage(callback: (page: SchoolWebPage) => void): Promise<() => void>
  onSchoolNativeModal(callback: (opened: boolean) => void): () => void
  /** A one-time note about the page the person is looking at. */
  onSchoolWebNotice(callback: (notice: SchoolWebNotice) => void): () => void
  onSchoolDownload(callback: (event: SchoolDownloadEvent) => void): () => void
  /** Locates a file saved to Downloads this session; false for unknown or moved files. */
  revealDownload(path: string): Promise<boolean>
  /** Shows (or clears, with `[]`) the registration queue on 教務Web pages. */
  setKyomuGuide(items: KyomuGuideItem[]): Promise<boolean>
}

export const schoolWebCommands = (
  { result, booleanCommand }: BridgeCommands,
  listen: ListenNative
): SchoolWebBridge => ({
  resolveSchoolUrl: (url, site) => result('resolve_school_url', { url, site }),
  openSchoolSite: (site, bounds, surface, entry) =>
    result('open_school_site', {
      site,
      bounds: bounds ?? null,
      surface,
      entry,
    }),
  schoolWebPage: async (site) =>
    requireValid(
      'school_web_page',
      await result('school_web_page', { site }),
      isSchoolWebPage
    ),
  setSchoolPageStyles: (site, on) => result('set_school_page_styles', { site, on }),
  onSchoolWebPage: async (callback) => {
    let disposed = false
    const unlisten = await listen<unknown>('school-web-page', (payload) => {
      if (!disposed && isSchoolWebPage(payload)) callback(payload)
    })
    return () => {
      disposed = true
      quietly(unlisten)
    }
  },
  setSchoolWebBounds: (bounds) => booleanCommand('set_school_web_bounds', { bounds }),
  leaveSchoolWeb: (surface) => booleanCommand('leave_school_web', { surface }),
  hideSchoolWeb: () => booleanCommand('hide_school_web'),
  schoolOtpIntent: (id, intent) => booleanCommand('school_otp_intent', { id, intent }),
  reloadSchoolWeb: (site) => booleanCommand('reload_school_web', { site }),
  cancelSchoolWebSignIn: (site) => booleanCommand('cancel_school_web_sign_in', { site }),
  navigateSchoolWeb: (site, url) => booleanCommand('navigate_school_web', { site, url }),
  schoolWebBack: (site) => booleanCommand('school_web_back', { site }),
  schoolWebForward: (site) => booleanCommand('school_web_forward', { site }),
  closeSchoolWebPopup: (site) => booleanCommand('close_school_web_popup', { site }),
  setSchoolWebZoom: (site, scale) =>
    booleanCommand('set_school_web_zoom', { site, scale }),
  onSchoolNativeModal: (callback) =>
    subscribe<boolean>(
      listen,
      'school-native-modal',
      (value) => (typeof value === 'boolean' ? value : undefined),
      callback
    ),
  onSchoolWebNotice: (callback) =>
    subscribe<SchoolWebNotice>(
      listen,
      'school-web-notice',
      (payload) =>
        payload &&
        typeof payload.site === 'string' &&
        payload.kind === 'reopened' &&
        typeof payload.url === 'string'
          ? payload
          : undefined,
      callback
    ),
  onSchoolDownload: (callback) =>
    subscribe<SchoolDownloadEvent>(
      listen,
      'school-download',
      (payload) => {
        if (
          payload &&
          typeof payload.site === 'string' &&
          (payload.state === 'started' ||
            payload.state === 'done' ||
            payload.state === 'failed') &&
          typeof payload.name === 'string' &&
          (payload.path === undefined || typeof payload.path === 'string') &&
          (payload.state !== 'done' || typeof payload.path === 'string')
        ) {
          const { site, state, name, path } = payload
          return { site, state, name, path }
        }
      },
      callback
    ),
  revealDownload: (path) => booleanCommand('reveal_download', { path }),
  setKyomuGuide: (items) => booleanCommand('set_kyomu_guide', { items }),
  configureSchoolWebPolicy: (policy) =>
    booleanCommand('configure_school_web_policy', { policy }),
})
