import { Button, Progress } from '@mantine/core'
import { Notice } from '@app/components/ui'
import type { ExamUploadStatus } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { attempt } from '@app/stores/notifications'

interface UploadProgressProps {
  status: ExamUploadStatus
}

/** Where an upload is: its phase, how much is sent, and a way to stop it
 * while Core can. */
export function UploadProgress({ status }: UploadProgressProps) {
  const { phase } = status
  const label =
    phase === 'idle' || phase === 'pending'
      ? t('common.loading')
      : t(`examShare.upload.${phase}`)
  return (
    <Notice
      tone="neutral"
      action={
        status.cancellable && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="muted"
            onClick={() => attempt(pastExamActions.cancelUpload())}
          >
            {t('common.cancel')}
          </Button>
        )
      }
    >
      {label}
      {phase === 'transferring' && status.total > 0 && (
        <Progress
          aria-label={label}
          mt="space2"
          value={(status.sent / status.total) * 100}
        />
      )}
    </Notice>
  )
}

interface UploadRecoveryProps {
  recover: () => void
}

/** An upload Core could not finish; recovering registers or clears it. */
export function UploadRecovery({ recover }: UploadRecoveryProps) {
  return (
    <Notice
      tone="warn"
      role="status"
      action={
        <Button size="compact-xs" variant="subtle" onClick={recover}>
          {t('examShare.upload.recover')}
        </Button>
      }
    >
      {t('examShare.upload.pending')}
    </Notice>
  )
}
