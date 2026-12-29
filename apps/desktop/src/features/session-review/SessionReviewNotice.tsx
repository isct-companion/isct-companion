import { Button, type AlertProps } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { Notice } from '@app/components/ui'
import { t } from '@app/i18n'
import { sessionReview } from '@app/stores/session-review'

/** The line while class changes wait for the person; it leaves with the last
 * of them, so it has no close button. */
export function SessionReviewNotice(margins: Pick<AlertProps, 'mx' | 'mt' | 'mb'>) {
  const count = useScheduleQuery({ kind: 'sessionReviews' }).value?.length
  if (!count) return null
  return (
    <Notice
      {...margins}
      role="status"
      tone="warn"
      action={
        <Button
          size="compact-xs"
          variant="outline"
          color="warn"
          onClick={() => sessionReview.open()}
        >
          {t('sessionReview.open')}
        </Button>
      }
    >
      {t('sessionReview.waiting', { count })}
    </Notice>
  )
}
