import type { MouseEvent } from 'react'
import { Badge, Group, Menu, Text, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { X } from 'lucide-react'
import { MenuActions } from '@app/components/ui'
import type { ClassLesson, SessionMark } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { useSettings } from '@app/stores/settings'
import { classDay, dateDay, lessonName } from './lesson-dates'
import styles from './lms.module.scss'

/** A class day's types, worded as the timetable's menu words its marks. */
export const DAY_TYPES: readonly (readonly [SessionMark, MessageKey])[] = [
  ['class', 'common.markAsClass'],
  ['exam', 'common.markAsExam'],
  ['quiz', 'common.markAsQuiz'],
  ['cancelled', 'common.markAsCancelled'],
]

interface DayTagProps {
  day: ClassLesson
}

/** The day's lesson, or why it has none. An exam is solid as on the timetable,
 * a quiz outlined before its lesson. */
function DayTag({ day }: DayTagProps) {
  if (day.status === 'exam')
    return (
      <Badge variant="filled" color="accent">
        {t('common.exam')}
      </Badge>
    )
  if (day.status === 'quiz')
    return (
      <>
        <Badge variant="outline" color="accent">
          {t('common.quiz')}
        </Badge>
        {lessonName(day)}
      </>
    )
  if (day.label) return lessonName(day)
  if (day.status === 'added') return t('lessonDates.added')
  if (day.status === 'cancelled') return t('lessonDates.cancelled')
  if (day.status === 'closed') return day.closed ?? t('lessonDates.closed')
  return null
}

interface ClassDayChipProps {
  day: ClassLesson
  picked: boolean
  pick: () => void
  menuOpen: boolean
  setMenuOpen: (open: boolean) => void
  setType: (mark: SessionMark) => void
  remove: () => void
}

/** One class day: a click opens its type menu, with a modifier key it picks
 * the day to set together with others. */
export function ClassDayChip({
  day,
  picked,
  pick,
  menuOpen,
  setMenuOpen,
  setType,
  remove,
}: ClassDayChipProps) {
  const { locale } = useSettings()
  const struck = day.meets ? undefined : 'line-through'
  const press = (event: MouseEvent) => {
    if (event.shiftKey || event.ctrlKey || event.metaKey) pick()
    else setMenuOpen(true)
  }
  return (
    <Menu
      opened={menuOpen}
      // Mantine would also open it on a click that picks the day.
      onChange={(open) => !open && setMenuOpen(false)}
      position="bottom-start"
    >
      <Group
        component="li"
        gap={0}
        align="stretch"
        wrap="nowrap"
        className={clsx(
          styles.classDayChip,
          !day.meets && styles.off,
          day.status === 'exam' && styles.exam,
          day.status === 'added' && styles.added,
          day.edited && styles.edited,
          picked && styles.picked
        )}
      >
        <Menu.Target>
          <UnstyledButton
            px="space4"
            py="space2"
            bdrs="xs"
            c={day.meets ? 'ink' : 'muted'}
            aria-pressed={picked}
            onClick={press}
          >
            <Text
              component="span"
              display="block"
              size="sm"
              lh="inherit"
              c="muted"
              td={struck}
            >
              {classDay(day.occurrence, locale)}
            </Text>
            <Group
              component="span"
              gap="space2"
              wrap="nowrap"
              fz="xs"
              fw="var(--type-block-weight)"
              td={struck}
            >
              <DayTag day={day} />
            </Group>
          </UnstyledButton>
        </Menu.Target>
        {day.status === 'added' && (
          <UnstyledButton
            pe="space3"
            lh={0}
            c="accent"
            aria-label={t('lessonDates.removeDate', { date: dateDay(day.date, locale) })}
            onClick={remove}
          >
            <X size={12} aria-hidden />
          </UnstyledButton>
        )}
      </Group>
      <Menu.Dropdown>
        <MenuActions
          actions={DAY_TYPES.map(([mark, label]) => ({
            label: t(label),
            current: day.mark === mark,
            run: () => setType(mark),
          }))}
        />
      </Menu.Dropdown>
    </Menu>
  )
}
