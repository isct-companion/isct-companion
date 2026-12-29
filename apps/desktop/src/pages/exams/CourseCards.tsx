import { Badge, Card, Group, Text } from '@mantine/core'
// The cards are the rows Lectures draws.
import { CourseRow } from '@app/features/courses/CourseRow'
import { examConflictLabel } from '@app/features/exams/ExamCards'
import type { ExamView } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { formatJst, monthDay } from '@app/lib/civil-date'
import { useSettings } from '@app/stores/settings'
import type { CourseCard } from './course-cards'
import type { ExamIndexState } from './use-exam-index'
import styles from './exams-page.module.scss'

/** An exam's label is filled, a quiz's outlined (slotledger
 * approach/chip-variants); a cancelled exam or a class is neither. */
const dateVariant = ({ kind, status }: ExamView) => {
  if (kind === 'class' || status === 'cancelled') return 'light'
  return kind === 'quiz' ? 'outline' : 'filled'
}

interface ExamDateProps {
  exam: ExamView
}

/** The first label: when the card's next exam is. */
function ExamDate({ exam }: ExamDateProps) {
  const { locale } = useSettings()
  const { date, startTime } = exam
  const variant = dateVariant(exam)
  const day = `${monthDay(date)} ${formatJst(date, locale, { weekday: 'short' })}`
  return (
    <Badge
      color={variant === 'light' ? 'muted' : 'course'}
      variant={variant}
      component="time"
      title={formatJst(date, locale, { date: true, weekday: 'short' })}
      data-exam-date
    >
      {[day, startTime].filter(Boolean).join(' ')}
    </Badge>
  )
}

interface CourseCardsProps {
  index: ExamIndexState
  cards: CourseCard[]
}

/** One card per course; a press shows it on the right. */
export function CourseCards({ index, cards }: CourseCardsProps) {
  return cards.map((card) => {
    const { id, title, code, instructor, color, exams } = card
    const [next] = exams
    const count = index.countOf(card)
    return (
      <Card key={id} padding={0} className={styles.courseCard} data-exam-card={id}>
        <CourseRow
          kind="exam"
          title={title}
          meta={[code || t('examShare.noSubjectCode'), instructor]
            .filter(Boolean)
            .join(' · ')}
          color={color}
          selected={card.id === index.selected?.id}
          onOpen={() => index.choose(card)}
          notes={
            <>
              {(next || Boolean(count)) && (
                <Group component="span" gap="space2" pt="space2">
                  {next && <ExamDate exam={next} />}
                  {Boolean(count) && (
                    <Badge color="muted" variant="light" data-paper-count>
                      {t('examShare.paperCount', { count })}
                    </Badge>
                  )}
                </Group>
              )}
              {exams.map(
                (exam) =>
                  exam.conflict && (
                    <Text key={exam.key} inherit truncate c="warn" fw={700}>
                      {examConflictLabel(exam)}
                    </Text>
                  )
              )}
            </>
          }
        />
      </Card>
    )
  })
}
