import { useLayoutEffect, useState } from 'react'
import { Button, Group, NavLink, ScrollArea, Stack, Tooltip } from '@mantine/core'
import { useMergedRef, useResizeObserver, useScrollIntoView } from '@mantine/hooks'
import clsx from 'clsx'
import { ContextMenu } from '@app/components/ui'
import { t } from '@app/i18n'
import { formatJst } from '@app/lib/civil-date'
import { useSettings } from '@app/stores/settings'
import { ClassDatePicker } from './ClassDatePicker'
import { useCoursePage } from './course-page'
import { recordLesson } from './lesson-dates'
import type { Section } from './use-course-view'
import { ACTIVITIES } from './use-outline-reading'
import styles from './lms.module.scss'

/** Keeps the current lesson visible on a rail that scrolls. */
function useCurrentInView(current: number | undefined, lessons: Section[]) {
  const { scrollableRef, targetRef, scrollIntoView } = useScrollIntoView<
    HTMLElement,
    HTMLDivElement
  >({ duration: 250 })
  const [sizeRef, { height }] = useResizeObserver<HTMLDivElement>()
  useLayoutEffect(() => {
    const rail = scrollableRef.current
    const stop = rail?.querySelector<HTMLElement>('[aria-current="step"]')
    if (!rail || !stop) return
    const top = stop.offsetTop
    const bottom = top + stop.offsetHeight
    if (top >= rail.scrollTop && bottom <= rail.scrollTop + rail.clientHeight) return
    targetRef.current = stop
    scrollIntoView({ alignment: 'center' })
  }, [current, lessons, height, scrollableRef, targetRef, scrollIntoView])
  return useMergedRef(scrollableRef, sizeRef)
}

interface LessonRailProps {
  current?: number
  goLesson: (id: number) => void
}

/** The numbered lessons, down the outline's left edge. Not Mantine's
 * TableOfContents: it draws its buttons itself, with no place for the tip and
 * the menu around each, and marks the heading nearest to its offset rather
 * than the lesson being read (use-outline-reading.ts). */
export function LessonRail({ current, goLesson }: LessonRailProps) {
  const { locale } = useSettings()
  const { view } = useCoursePage()
  const { content, lessons, atIndex, pendingAssignmentIds } = view
  const [placing, setPlacing] = useState<Section | null>(null)
  const rail = useCurrentInView(current, lessons)

  // Which class a lesson was is set from its menu; Core matches every class
  // on its own (slotledger `3eb157`).
  const menuOf = (lesson: Section) => {
    const place = {
      label: t('lessonDates.chooseClassDate'),
      run: () => setPlacing(lesson),
    }
    const classAt = content?.classAt
    if (!classAt) return [place]
    const day = formatJst(classAt, locale, { date: true, weekday: 'short' })
    return [
      {
        label: t('course.makeThisTheDayClass', { day }),
        run: () => recordLesson(content, classAt, lesson, locale),
      },
      place,
    ]
  }
  const isDue = (lesson: Section) =>
    lesson.assignmentIds.some((id) => pendingAssignmentIds.has(id))

  return (
    <>
      <Stack
        component="nav"
        gap={0}
        justify="safe center"
        flex="none"
        w="max-content"
        mih={0}
        py="space6"
        className={styles.lmsLessonRail}
        aria-label={t('lms.lessons')}
        ref={rail}
      >
        {lessons.map((lesson, index) => (
          <Tooltip
            key={lesson.id}
            label={lesson.title}
            disabled={!lesson.title}
            position="right"
          >
            <ContextMenu actions={menuOf(lesson)}>
              <NavLink
                component="button"
                type="button"
                className={clsx(
                  styles.lmsLessonStop,
                  // The lesson the course is at, and those before it.
                  index <= atIndex && styles.held,
                  isDue(lesson) && styles.due
                )}
                classNames={{
                  section: styles.lmsLessonTick,
                  body: styles.lmsLessonBody,
                }}
                color="accent"
                active={lesson.id === current}
                aria-current={lesson.id === current ? 'step' : undefined}
                onClick={() => goLesson(lesson.id)}
                leftSection={<span />}
                label={
                  <span className={styles.lmsRailLabel} data-label={lesson.label}>
                    <span>{lesson.label}</span>
                  </span>
                }
              />
            </ContextMenu>
          </Tooltip>
        ))}
      </Stack>
      {content && (
        <ClassDatePicker
          lesson={placing}
          content={content}
          onClose={() => setPlacing(null)}
        />
      )}
    </>
  )
}

interface SectionTabsProps {
  sections: Section[]
  hasActivities: boolean
  current?: number
  goLesson: (id: number) => void
}

/** The sections without a number (一般, 連絡先 …) and the course's activities,
 * in a row over the outline. */
export function SectionTabs({
  sections,
  hasActivities,
  current,
  goLesson,
}: SectionTabsProps) {
  const tabs = sections.map(({ id, title }) => ({ id, title }))
  if (hasActivities) tabs.push({ id: ACTIVITIES, title: t('lms.activities') })
  return (
    <nav aria-label={t('lms.lessons')}>
      <ScrollArea type="never" scrollbars="x">
        <Group gap="space2" wrap="nowrap" px="space6" pb="space4">
          {tabs.map(({ id, title }) => (
            <Button
              key={id}
              size="compact-xs"
              radius="xl"
              variant="light"
              color={current === id ? 'accent' : 'muted'}
              aria-current={current === id ? 'step' : undefined}
              onClick={() => goLesson(id)}
            >
              {title}
            </Button>
          ))}
        </Group>
      </ScrollArea>
    </nav>
  )
}
