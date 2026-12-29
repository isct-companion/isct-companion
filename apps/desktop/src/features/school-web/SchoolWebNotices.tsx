import { useEffect } from 'react'
import { Button } from '@mantine/core'
import { useExpiring } from '@app/hooks/use-expiring'
import { DownloadNotice } from '@app/components/DownloadNotice'
import { Notice } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { desktopBridge, type SchoolWebNotice } from '@app/api/desktop-bridge'
import type {
  SchoolDownloadEvent,
  SchoolLoadFailure,
  SchoolSite,
  SchoolWebPage,
} from '@app/generated/persistence'
import { OtpNotice } from './OtpNotice'
import { accountName, type SchoolWebProps } from './SchoolWebControls'

/** Core's one-time notes about the page on screen. */
const NOTE_TEXT: Record<SchoolWebNotice['kind'], MessageKey> = {
  reopened: 'web.reopenedThisPageWithoutSending',
}

const FAILURE_TEXT: Record<SchoolLoadFailure, MessageKey> = {
  offline: 'web.thisPageCouldNotBe',
  'host-not-found': 'web.thisPageCouldNotBeOpened',
  unreachable: 'web.thisPageCouldNotBeOpenedIts',
  insecure: 'web.thisPageCouldNotBeOpenedThe',
  cleartext: 'web.thisPageUsesAnUnencrypted',
  other: 'web.thisPageCouldNotBeOpened2',
  // Core drops a cancelled load instead of reporting it.
  cancelled: 'web.thisPageCouldNotBeOpened2',
}

/** Core's last note about `site` and its last download, each for a while. */
function useSiteEvents(site: SchoolSite) {
  const [note, showNote] = useExpiring<SchoolWebNotice['kind']>()
  const [download, showDownload] = useExpiring<SchoolDownloadEvent>()
  useEffect(() => {
    const disposeNotice = desktopBridge.onSchoolWebNotice((next) => {
      if (next.site === site) showNote(next.kind, 6000)
    })
    const disposeDownload = desktopBridge.onSchoolDownload((event) => {
      if (event.site === site)
        showDownload(event, event.state === 'started' ? undefined : 30_000)
    })
    return () => {
      disposeNotice()
      disposeDownload()
      showNote(undefined)
      showDownload(undefined)
    }
  }, [site, showNote, showDownload])
  return { note, download }
}

/**
 * The lines between a surface's toolbar and the school page, the same on
 * every surface: a sign-in by hand, the popup in front, a failed load, Core's
 * one-time note and a file being saved. They sit outside the element the
 * native view covers, which a toast at the bottom of the window does not. A
 * sign-in Core runs or stopped is the view's panel (`SchoolWebPanel`), and the
 * saved account's sign-in is the toolbar's card (`SchoolWebAccountCard`).
 */
export function SchoolWebNotices({ site, page, onError }: SchoolWebProps) {
  const { note, download } = useSiteEvents(site)
  const closePopup = () => void desktopBridge.closeSchoolWebPopup(site).catch(onError)
  return (
    <>
      {page?.otp && <OtpNotice key={page.otp.id} otp={page.otp} onError={onError} />}
      {page?.byHand && !page.access && page.account && (
        <Notice
          data-web-notice
          tone="neutral"
          action={
            <Button size="compact-xs" variant="subtle" color="muted" onClick={closePopup}>
              {t('common.cancel')}
            </Button>
          }
        >
          {t('web.signIn.byHand', { account: t(accountName[page.account]) })}
        </Notice>
      )}
      {page && page.popups > 0 && (
        <Notice
          data-web-notice
          tone="neutral"
          action={
            <Button size="compact-xs" variant="subtle" onClick={closePopup}>
              {t('web.closeWindow')}
            </Button>
          }
        >
          {t('web.popupWindow')}
        </Notice>
      )}
      {page?.notice && (
        <LoadFailure site={site} failure={page.notice} onError={onError} />
      )}
      {note && (
        <Notice data-web-notice tone="neutral">
          {t(NOTE_TEXT[note])}
        </Notice>
      )}
      {download && <DownloadNotice download={download} onError={onError} />}
    </>
  )
}

interface LoadFailureProps {
  site: SchoolSite
  failure: NonNullable<SchoolWebPage['notice']>
  onError: (error: unknown) => void
}

function LoadFailure({ site, failure, onError }: LoadFailureProps) {
  const { url, reason } = failure
  return (
    <Notice
      data-web-notice
      tone="danger"
      action={
        url && (
          <>
            {reason !== 'cleartext' && (
              <Button
                size="compact-xs"
                variant="subtle"
                onClick={() =>
                  void desktopBridge.navigateSchoolWeb(site, url).catch(onError)
                }
              >
                {t('common.retry')}
              </Button>
            )}
            <Button
              size="compact-xs"
              variant="subtle"
              onClick={() => void desktopBridge.openExternal(url).catch(onError)}
            >
              {t('common.openInBrowser')}
            </Button>
          </>
        )
      }
    >
      {t(FAILURE_TEXT[reason])}
    </Notice>
  )
}
