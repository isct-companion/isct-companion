import { Badge, Button, Group, Stack, Text } from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { ConflictChoice } from '@app/components/ConflictChoice'
import { confirmAction } from '@app/components/confirm'
import { Modal } from '@app/components/ui'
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
  if (!opened || !waiting.value) return null
  return (
    <ReviewModal reviews={waiting.value} named={opened.id} pending={waiting.pending} />
  )
}

function ReviewModal(props: SessionReviewProps) {
  const dialog = useSessionReview(props)
  const { review, busy } = dialog
  if (dialog.finished) return null
  return (
    <Modal
      opened
      busy={dialog.saving}
      onClose={sessionReview.close}
      title={review?.title ?? t('sessionReview.title')}
    >
      <Stack aria-busy={busy}>
        {dialog.changed && (
          <Text role="status" fw={600}>
            {t('sessionReview.changed')}
          </Text>
        )}
        {review ? (
          <ReviewDetail
            key={review.id}
            review={review}
            busy={busy}
            decide={(decision) => dialog.decide(review, decision)}
          />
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
  return reviews.map((row) => (
    <Group key={row.id} justify="space-between" wrap="nowrap">
      <div>
        <Text fw={600}>{row.title}</Text>
        <Text size="sm">{lessonText(row.changed, locale)}</Text>
      </div>
      <Button variant="light" flex="none" onClick={() => choose(row.id)}>
        {t('sessionReview.open')}
      </Button>
    </Group>
  ))
}

interface ReviewDetailProps {
  review: SessionReview
  busy: boolean
  decide: (decision: SessionDecision) => void
}

function ReviewDetail(props: ReviewDetailProps) {
  const { issue } = props.review
  return (
    <>
      <Text>{t(ISSUE_TEXT[issue])}</Text>
      {issue === 'fields' ? <FieldChoices {...props} /> : <LessonChoice {...props} />}
    </>
  )
}

/** The same class on both sides: each field that differs is settled alone. */
function FieldChoices({ review, busy, decide }: ReviewDetailProps) {
  const { locale } = useSettings()
  return (
    <>
      <Text size="sm">{lessonText(review.changed, locale)}</Text>
      {review.fields.map(({ field, mine, current }) => (
        <ConflictChoice
          key={field}
          label={t(FIELD_LABELS[field])}
          mine={fieldValue(field, mine)}
          published={fieldValue(field, current)}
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
      {candidates.length > 0 && (
        <Stack gap="space3">
          <Text fw={600}>{t('sessionReview.whichClass')}</Text>
          {candidates.map((lesson) => {
            const { date, startTime, endTime } = lesson
            return (
              <Button
                key={`${date} ${startTime} ${endTime}`}
                variant="light"
                disabled={busy}
                rightSection={
                  isSameLesson(lesson, suggested) && (
                    <Badge>{t('sessionReview.nearest')}</Badge>
                  )
                }
                onClick={() => decide({ kind: 'attach', date, startTime, endTime })}
              >
                {lessonText(lesson, locale)}
              </Button>
            )
          })}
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
