import { BookOpen, FileText } from 'lucide-react'
import { Button, EmptyState } from '@mantine/core'
import { ExternalLink } from '@app/components/ExternalLink'
import type { ExamAccountStatus } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions, type ExamAccountAction } from '@app/stores/exam-actions'
import { attempt } from '@app/stores/notifications'
import { useExamsPage } from './exams-page-context'

interface AccountGateProps {
  status: ExamAccountStatus
  /** The action running; while it runs no other starts. */
  pending?: ExamAccountAction
  run: (action: ExamAccountAction) => void
}

/** Everything before a usable session: sign in, the terms, or why not. */
export function AccountGate({ status, pending, run }: AccountGateProps) {
  const { site } = useExamsPage()
  if (status === 'unsupported')
    return (
      <EmptyState
        size="sm"
        role="alert"
        description={t('error.exam-share-unsupported')}
      />
    )
  if (status === 'needsConsent')
    return (
      <EmptyState size="sm" icon={<FileText />} description={t('examShare.consentHint')}>
        {site && (
          <span>
            <ExternalLink href={site.terms}>{t('examShare.terms')}</ExternalLink>
            {' · '}
            <ExternalLink href={site.privacy}>{t('examShare.privacy')}</ExternalLink>
          </span>
        )}
        <Button
          loading={pending === 'acceptTerms'}
          disabled={!!pending}
          onClick={() => run('acceptTerms')}
        >
          {t('examShare.accept')}
        </Button>
        <Button
          variant="subtle"
          color="muted"
          loading={pending === 'decline'}
          disabled={!!pending}
          onClick={() => run('decline')}
        >
          {t('examShare.decline')}
        </Button>
      </EmptyState>
    )
  // Only signing in shows here: a refusal that just ended is not one.
  const connecting = pending === 'connect'
  return (
    <EmptyState
      size="sm"
      icon={<BookOpen />}
      description={t(connecting ? 'examShare.connectingHint' : 'examShare.connectHint')}
    >
      <Button loading={connecting} onClick={() => run('connect')}>
        {t('examShare.connect')}
      </Button>
      {connecting && (
        <Button
          variant="subtle"
          color="muted"
          onClick={() => attempt(pastExamActions.cancelConnect())}
        >
          {t('common.cancel')}
        </Button>
      )}
    </EmptyState>
  )
}
