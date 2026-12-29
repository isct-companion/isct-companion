import { Button } from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { t } from '@app/i18n'
import { attempt } from '@app/stores/notifications'
import { Row } from './parts'
import { PROVIDER_NAMES } from './use-cloud-sync'

/** Google Drive while its sign-in is open in the browser. The browser cannot
 * tell that its page was closed, so the row offers the way out. */
export function DriveSignInRow() {
  const cancel = () => attempt(desktopBridge.cancelCloudSignIn())

  return (
    <Row
      id="cloud"
      group
      titleText={PROVIDER_NAMES['google-drive']}
      hint={t('settings.backup.waitingForBrowserSignIn')}
    >
      <Button variant="subtle" color="muted" onClick={cancel}>
        {t('common.cancel')}
      </Button>
    </Row>
  )
}
