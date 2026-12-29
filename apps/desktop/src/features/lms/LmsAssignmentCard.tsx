import { Badge, Box, Button, Group, Text, Title, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import type { BadgeColor } from '@app/components/ui'
import { DueChip } from '@app/features/assignments/DueChip'
import { markAssignment } from '@app/features/assignments/marks'
import type { AssignmentState } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { assignmentRowStatus } from '@app/lib/academic'
import { formatJst } from '@app/lib/civil-date'
import type { Assignment } from '@app/lib/model'
import { useSettings } from '@app/stores/settings'
import { AssignmentWorkspaceFooter } from './AssignmentWorkspaceCard'
import { useCoursePage } from './course-page'
import { CourseText } from './CourseText'
import { LmsIcon } from './LmsIcon'
import styles from './lms.module.scss'

interface StateLook {
  /** Its class on the card. */
  look: 'open' | 'missed' | 'done' | 'graded'
  color: BadgeColor
  label: MessageKey
}

const STATES: Record<AssignmentState, StateLook> = {
  open: { look: 'open', color: 'muted', label: 'common.noDeadline' },
  overdue: { look: 'missed', color: 'danger', label: 'lms.notSubmitted' },
  closed: { look: 'missed', color: 'danger', label: 'lms.notSubmitted' },
  done: { look: 'done', color: 'ok', label: 'common.done' },
  submitted: { look: 'done', color: 'ok', label: 'common.submitted' },
  graded: { look: 'graded', color: 'ok', label: 'common.graded' },
}

interface LmsAssignmentCardProps {
  assignment: Assignment
  /** Whether the teacher's text shows. */
  showBody: boolean
  /** Shows or hides that text; left out while a search shows it. */
  toggleBody?: () => void
}

/** Assignment card: state and deadline first, the teacher's text on request. */
export function LmsAssignmentCard({
  assignment: a,
  showBody,
  toggleBody,
}: LmsAssignmentCardProps) {
  const { locale } = useSettings()
  const { view, reader, original } = useCoursePage()
  const { taskView } = view
  const detail = view.details.get(a.id)
  const state = taskView?.states?.[a.id] ?? detail?.state
  const availability = taskView?.handInAvailability?.[a.id] ?? detail?.handInAvailability
  const deadline = detail?.deadline ?? taskView?.deadlines?.[a.id]
  const { finished, doneOffered } = assignmentRowStatus(state)
  const marked = state === 'done'
  const shown = state && STATES[state]
  const body = (original ? detail?.originalBodyHtml : null) ?? detail?.bodyHtml ?? ''
  const hasBody = Boolean(body || a.details?.trim())
  const submit = (preparedUrl?: string) =>
    reader.open({
      id: `official:${a.id}`,
      title: a.title,
      kind: 'official',
      url: preparedUrl ?? a.sourceUrl,
    })
  return (
    <article
      className={clsx(styles.lmsAssignmentCard, shown && styles[shown.look])}
      data-assignment={a.id}
    >
      {/* The chip goes below the title before it squeezes it to a sliver. */}
      <Group component="header" gap="space2" justify="space-between" align="flex-start">
        <Box flex="1 1 220px" miw={0}>
          <Title order={4} size="h3">
            {hasBody && toggleBody ? (
              <UnstyledButton
                className={styles.lmsAssignmentToggle}
                aria-expanded={showBody}
                onClick={toggleBody}
              >
                {a.title}
                <LmsIcon
                  name="chevron"
                  size={12}
                  className={styles.lmsAssignmentChevron}
                />
              </UnstyledButton>
            ) : (
              a.title
            )}
          </Title>
          {deadline && (
            <Text
              component="time"
              display="block"
              size="sm"
              c="muted"
              dateTime={deadline.at}
            >
              {t('lms.due')}{' '}
              {formatJst(deadline.at, locale, {
                date: true,
                weekday: 'short',
                time: true,
              })}
            </Text>
          )}
        </Box>
        {deadline && !finished ? (
          <DueChip due={deadline} />
        ) : (
          shown && (
            <Badge color={shown.color}>
              {t(shown.label)}
              {state === 'graded' && a.grade && ` ${a.grade}`}
            </Badge>
          )
        )}
      </Group>
      {showBody && hasBody && (
        <div className={styles.lmsAssignmentBody}>
          {body ? <CourseText html={body} /> : <p>{a.details}</p>}
        </div>
      )}
      <AssignmentWorkspaceFooter
        assignment={a}
        state={state}
        availability={availability}
        dueAt={deadline?.at}
        mark={
          // Work handed in on paper never shows as submitted on the LMS.
          doneOffered && (
            <Button variant="subtle" onClick={() => markAssignment(a, 'done', !marked)}>
              {t(marked ? 'common.markNotDone' : 'common.markDone')}
            </Button>
          )
        }
        submit={a.sourceUrl && availability !== 'unavailable' ? submit : undefined}
      />
    </article>
  )
}
