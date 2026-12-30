import { Badge, Button, Group, NavLink, Stack, Text } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { ConflictChoice } from '@app/components/ConflictChoice'
import { confirmAction } from '@app/components/confirm'
import { ErrorBanner, Modal, Skeleton } from '@app/components/ui'
import type {
  ReviewLesson,
  SessionDecision,
  SessionField,
  SessionIssue,
  SessionReview,
} from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { sessionReview, useOpenSessionReview } from '@app/stores/session-review'
import { useSettings } from '@app/stores/settings'
import { fieldValue, lessonText } from './lesson-text'
import { useSessionReview, type SessionReviewProps } from './use-session-review'

const ISSUE_TEXT: Record<SessionIssue, MessageKey> = {
  fields: 'sessionReview.fields',
  missing: 'sessionReview.missing',
  occupied: 'sessionReview.occupied',
  ambiguous: 'sessionReview.ambiguous',
}

const FIELD_LABELS: Record<SessionField, MessageKey> = {
  when: 'sessionReview.time',
  room: 'common.room',
  mark: 'sessionReview.kind',
  title: 'courses.title',
  exam: 'common.exam',
}

const isSameLesson = (a: ReviewLesson, b: ReviewLesson | null) =>
  a.date === b?.date && a.startTime === b.startTime && a.endTime === b.endTime

/** The class changes that wait for the person, once something opened them. */
export function SessionReviewDialog() {
  const opened = useOpenSessionReview((state) => state.opened)
  const waiting = useScheduleQuery({ kind: 'sessionReviews' }, opened !== null)
  if (!opened) return null
  const { value: reviews, pending, error, retry } = waiting
  if (!reviews)
    return (
      <Modal opened onClose={sessionReview.close} title={t('sessionReview.title')}>
        {error ? (
          <ErrorBanner onRetry={retry}>{error}</ErrorBanner>
        ) : (
          <Skeleton count={2} />
        )}
      </Modal>
    )
  return (
    <ReviewModal
      reviews={reviews}
      named={opened.id}
      pending={pending}
      failure={error}
      retry={retry}
    />
  )
}

interface ReviewModalProps extends SessionReviewProps {
  retry?: () => void
}

function ReviewModal({ retry, ...props }: ReviewModalProps) {
  const dialog = useSessionReview(props)
  const { review, busy } = dialog
  if (dialog.finished) return null
  const Detail = review?.issue === 'fields' ? FieldChoices : LessonChoice
  return (
    <Modal
      opened
      busy={dialog.saving}
      onClose={sessionReview.close}
      title={review?.title ?? t('sessionReview.title')}
    >
      <Stack aria-busy={busy}>
        {props.failure && <ErrorBanner onRetry={retry}>{props.failure}</ErrorBanner>}
        {dialog.changed && (
          <Text role="status" fw={600}>
            {t('sessionReview.changed')}
          </Text>
        )}
        {review ? (
          <>
            <Text>{t(ISSUE_TEXT[review.issue])}</Text>
            <Detail
              key={review.id}
              review={review}
              busy={busy}
              decide={(decision) => dialog.decide(review, decision)}
            />
          </>
        ) : (
          <ReviewList reviews={props.reviews} choose={dialog.choose} />
        )}
        {dialog.error && (
          <Text size="sm" c="danger" role="alert">
            {dialog.error}
          </Text>
        )}
        {review && dialog.back && (
          <Group>
            <Button variant="subtle" color="muted" disabled={busy} onClick={dialog.back}>
              {t('common.back')}
            </Button>
          </Group>
        )}
      </Stack>
    </Modal>
  )
}

interface ReviewListProps {
  reviews: SessionReview[]
  choose: (id: string) => void
}

function ReviewList({ reviews, choose }: ReviewListProps) {
  const { locale } = useSettings()
  return (
    <Stack gap={0}>
      {reviews.map(({ id, title, changed }) => (
        <NavLink
          key={id}
          component="button"
          type="button"
          label={title}
          description={lessonText(changed, locale)}
          onClick={() => choose(id)}
        />
      ))}
    </Stack>
  )
}

interface ReviewDetailProps {
  review: SessionReview
  busy: boolean
  decide: (decision: SessionDecision) => void
}

/** The same class on both sides: each field that differs is settled alone. */
function FieldChoices({ review, busy, decide }: ReviewDetailProps) {
  const { locale } = useSettings()
  const rows = review.fields.map(({ field, mine, current }) => ({
    field,
    label: t(FIELD_LABELS[field]),
    mine: fieldValue(field, mine),
    published: fieldValue(field, current),
  }))
  return (
    <>
      <Text size="sm">{lessonText(review.changed, locale)}</Text>
      {rows.map(({ field, ...values }) => (
        <ConflictChoice
          key={field}
          {...values}
          busy={busy}
          onKeep={() => decide({ kind: 'keep', field })}
          onFollow={() => decide({ kind: 'follow', field })}
        />
      ))}
    </>
  )
}

/** The class itself is in doubt: which one the edit belongs to, if any. */
function LessonChoice({ review, busy, decide }: ReviewDetailProps) {
  const { locale } = useSettings()
  const { current, candidates, suggested } = review
  const mine = lessonText(review.changed, locale)
  const lessons = candidates.map((lesson) => ({
    label: lessonText(lesson, locale),
    nearest: isSameLesson(lesson, suggested),
    at: { date: lesson.date, startTime: lesson.startTime, endTime: lesson.endTime },
  }))

  const discard = async () => {
    const agreed = await confirmAction(
      t('sessionReview.discardBody', { value: mine }),
      t('sessionReview.discard'),
      { title: t('sessionReview.discardTitle') }
    )
    if (agreed) decide({ kind: 'discard' })
  }

  return (
    <>
      <div>
        <Text size="sm">{t('exam.yourEditValue', { value: mine })}</Text>
        {current && (
          <Text size="sm">
            {t('sessionReview.now', { value: lessonText(current, locale) })}
          </Text>
        )}
      </div>
      {lessons.length > 0 && (
        <Stack gap="space3">
          <Text fw={600}>{t('sessionReview.whichClass')}</Text>
          {lessons.map(({ label, nearest, at }) => (
            <Button
              key={label}
              variant="light"
              disabled={busy}
              rightSection={nearest && <Badge>{t('sessionReview.nearest')}</Badge>}
              onClick={() => decide({ kind: 'attach', ...at })}
            >
              {label}
            </Button>
          ))}
        </Stack>
      )}
      <Group justify="space-between">
        <Button
          variant="subtle"
          color="danger"
          disabled={busy}
          onClick={() => void discard()}
        >
          {t('sessionReview.discard')}
        </Button>
        {review.canKeepAsOwn && (
          <Button
            variant="light"
            disabled={busy}
            onClick={() => decide({ kind: 'personal' })}
          >
            {t('sessionReview.keepAsOwn')}
          </Button>
        )}
      </Group>
    </>
  )
}
