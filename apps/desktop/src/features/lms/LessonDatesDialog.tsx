import { useState } from 'react'
import { Button, EmptyState, Group, Text, TextInput } from '@mantine/core'
import { CalendarDays, Redo2, Undo2, X } from 'lucide-react'
import { FormActions, IconButton, Modal } from '@app/components/ui'
import type { ClassLesson, SessionMark } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { useSettings } from '@app/stores/settings'
import { ClassDayChip, DAY_TYPES } from './ClassDayChip'
import { useCoursePage } from './course-page'
import { dateDay } from './lesson-dates'
import { toggled } from './use-lms-reader'
import { useClassDays } from './use-class-days'

interface LessonDatesDialogProps {
  opened: boolean
  onClose: () => void
}

/** The course's class days as chips (slotledger `3eb157`): set the type of one
 * or several, add a day (or Quick add the next one), undo or redo a step, and
 * Save writes it all at once. The lessons shown follow the days that take
 * place before anything is saved. */
export function LessonDatesDialog({ opened, onClose }: LessonDatesDialogProps) {
  const { locale } = useSettings()
  const { course, view: page } = useCoursePage()
  const days = useClassDays(course.id, page.now, opened)
  const [date, setDate] = useState('')
  const [menuFor, setMenuFor] = useState<string | null>(null)
  /** The days picked to set together, by their class. */
  const [picked, setPicked] = useState<string[]>([])
  const { view } = days
  const classes = view?.classes ?? []
  const quickAdd = view?.quickAdd

  const setType = (chosen: ClassLesson[], mark: SessionMark) =>
    days.change({
      kind: 'mark',
      occurrences: chosen.map((day) => day.occurrence),
      mark,
    })
  const setPickedType = (mark: SessionMark) => {
    setType(
      classes.filter((day) => picked.includes(day.occurrence)),
      mark
    )
    setPicked([])
  }
  const addDate = () => {
    days.change({ kind: 'add', date })
    setDate('')
  }
  const close = () => {
    setPicked([])
    setMenuFor(null)
    setDate('')
    days.reset()
    onClose()
  }
  const save = () => {
    days.save()
    close()
  }

  return (
    <Modal opened={opened} onClose={close} title={t('lessonDates.title')}>
      <Text size="sm" c="muted" mb="space6">
        {t('lessonDates.intro')}
      </Text>
      {view && !classes.length ? (
        <EmptyState
          icon={<CalendarDays />}
          size="sm"
          description={t('lessonDates.empty')}
        />
      ) : (
        <Group component="ul" gap="space3">
          {classes.map((day) => (
            <ClassDayChip
              key={day.occurrence}
              day={day}
              picked={picked.includes(day.occurrence)}
              pick={() => setPicked(toggled(picked, day.occurrence))}
              menuOpen={menuFor === day.occurrence}
              setMenuOpen={(open) => setMenuFor(open ? day.occurrence : null)}
              setType={(mark) => setType([day], mark)}
              remove={() => days.change({ kind: 'remove', occurrence: day.occurrence })}
            />
          ))}
        </Group>
      )}
      {picked.length > 0 && (
        <Group gap="space3" mt="space5" role="toolbar">
          <Text component="span" size="sm" c="muted">
            {t('lessonDates.picked', { count: picked.length })}
          </Text>
          {DAY_TYPES.map(([mark, label]) => (
            <Button key={mark} variant="subtle" onClick={() => setPickedType(mark)}>
              {t(label)}
            </Button>
          ))}
          <IconButton label={t('common.clear')} onClick={() => setPicked([])}>
            <X size={16} aria-hidden />
          </IconButton>
        </Group>
      )}
      {view?.tooMany && (
        <Text size="sm" c="warn" mt="space5" role="status">
          {t('lessonDates.tooMany', { held: view.held, lessons: view.lessons })}
        </Text>
      )}
      <Group gap="space4" mt="space7">
        <TextInput
          type="date"
          aria-label={t('lessonDates.addDate')}
          min={view?.classFrom ?? undefined}
          max={view?.classTo ?? undefined}
          value={date}
          onChange={(event) => setDate(event.target.value)}
        />
        <Button
          variant="subtle"
          disabled={!date || view?.takenDates.includes(date)}
          onClick={addDate}
        >
          {t('lessonDates.addDate')}
        </Button>
        {quickAdd && (
          <Button
            variant="subtle"
            onClick={() => days.change({ kind: 'add', date: quickAdd })}
          >
            {t('lessonDates.quickAdd', { date: dateDay(quickAdd, locale) })}
          </Button>
        )}
      </Group>
      <FormActions
        mt="space7"
        onCancel={close}
        submitProps={{ type: 'button', disabled: !view?.unsaved, onClick: save }}
        start={
          <Group gap="space1">
            <IconButton
              label={t('common.undo')}
              disabled={!days.canUndo}
              onClick={days.undo}
            >
              <Undo2 size={16} aria-hidden />
            </IconButton>
            <IconButton
              label={t('lessonDates.redo')}
              disabled={!days.canRedo}
              onClick={days.redo}
            >
              <Redo2 size={16} aria-hidden />
            </IconButton>
          </Group>
        }
      />
    </Modal>
  )
}
