import { EmptyState, NavLink, Stack, Text } from '@mantine/core'
import { CalendarDays } from 'lucide-react'
import { Modal } from '@app/components/ui'
import type { CourseContent } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { useSettings } from '@app/stores/settings'
import { classDay, lessonName, recordLesson, type Lesson } from './lesson-dates'

interface ClassDatePickerProps {
  /** The lesson to place; null while the picker is closed. */
  lesson: Lesson | null
  content: CourseContent
  onClose: () => void
}

/** Which class a lesson was: the course's classes that take place only, so
 * a day without its class cannot be chosen. */
export function ClassDatePicker({ lesson, content, onClose }: ClassDatePickerProps) {
  const { locale } = useSettings()
  const held = content.classes.filter((day) => day.takesPlace)
  const choose = (occurrence: string) => {
    if (!lesson) return
    recordLesson(content, occurrence, lesson, locale)
    onClose()
  }
  return (
    <Modal
      opened={lesson != null}
      onClose={onClose}
      title={lesson && t('lessonDates.pickClass', { lesson: lessonName(lesson) })}
    >
      {held.length === 0 ? (
        <EmptyState
          icon={<CalendarDays />}
          size="sm"
          description={t('lessonDates.empty')}
        />
      ) : (
        <Stack component="ol" gap={0}>
          {held.map((item) => (
            <li key={item.occurrence}>
              <NavLink
                component="button"
                type="button"
                c={item.held ? 'muted' : undefined}
                label={classDay(item.occurrence, locale)}
                description={`${item.startTime}–${item.endTime}`}
                rightSection={
                  <Text component="span" size="sm" c="muted">
                    {lessonName(item)}
                  </Text>
                }
                onClick={() => choose(item.occurrence)}
              />
            </li>
          ))}
        </Stack>
      )}
    </Modal>
  )
}
