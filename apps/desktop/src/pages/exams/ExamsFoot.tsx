import { Inbox, Library } from 'lucide-react'
import { Box, Button, Group, Menu, Text } from '@mantine/core'
import { confirmAction } from '@app/components/confirm'
import { PlaceButton } from '@app/features/courses/PlaceButton'
import type { ExamAccount, ExamUploadPhase } from '@app/generated/persistence'
import { t } from '@app/i18n'
import type { ExamAccountAction } from '@app/stores/exam-actions'
import { notify } from '@app/stores/notifications'
import { AccountGate } from './AccountGate'
import { useExamsPage } from './exams-page-context'

/** The upload phases in which a file is on its way; the account stays
 * until it has arrived or stopped. */
const UPLOADING: ExamUploadPhase[] = [
  'preparing',
  'transferring',
  'registering',
  'cleaning',
]

interface ExamsFootProps {
  account: ExamAccount
  /** The account action running. */
  pending?: ExamAccountAction
  /** Resolves whether the action was done. */
  change: (action: ExamAccountAction) => Promise<boolean>
}

/** The list column's foot: the other two lists, the partner's name and the
 * account, or the way to connect one. */
export function ExamsFoot({ account, pending, change }: ExamsFootProps) {
  const { place, go } = useExamsPage()
  const connected = account.status === 'connected'
  return (
    <Group component="footer" variant="foot">
      {!connected && (
        <Box w="100%">
          <AccountGate
            status={account.status}
            pending={pending}
            run={(action) => void change(action)}
          />
        </Box>
      )}
      {connected && place === 'exams' && (
        <Group gap="space2" w="100%">
          <PlaceButton
            icon={Inbox}
            label={t('examShare.requests')}
            open={() => go('requests')}
          />
          <PlaceButton
            icon={Library}
            label={t('examShare.library')}
            open={() => go('library')}
          />
        </Group>
      )}
      <Text size="sm" c="muted" mr="auto">
        {t('examShare.partner')}
      </Text>
      {connected && <AccountMenu account={account} change={change} />}
    </Group>
  )
}

function AccountMenu({ account, change }: Omit<ExamsFootProps, 'pending'>) {
  const disconnect = async () => {
    const confirmed = await confirmAction(
      t('examShare.disconnectHint'),
      t('examShare.disconnect')
    )
    if (confirmed) await change('disconnect')
  }
  const deleteAccount = async () => {
    const confirmed = await confirmAction(
      t('examShare.deleteAccountBody'),
      t('examShare.deleteAccount'),
      { title: t('examShare.deleteAccountTitle') }
    )
    if (confirmed && (await change('deleteAccount')))
      notify.info(t('examShare.accountDeleted'))
  }
  return (
    <Menu position="top-start">
      <Menu.Target>
        <Button variant="subtle" color="muted" maw={260}>
          {account.email ?? t('examShare.account')}
        </Button>
      </Menu.Target>
      <Menu.Dropdown>
        <Menu.Item color="danger" onClick={() => void disconnect()}>
          {t('examShare.disconnect')}
        </Menu.Item>
        <Menu.Item
          color="danger"
          disabled={UPLOADING.includes(account.upload.phase)}
          onClick={() => void deleteAccount()}
        >
          {t('examShare.deleteAccount')}
        </Menu.Item>
      </Menu.Dropdown>
    </Menu>
  )
}
