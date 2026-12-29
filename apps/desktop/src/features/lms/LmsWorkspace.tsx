import { lazy, Suspense, useState, type ReactNode } from 'react'
import { Button, Group, ScrollArea, Stack } from '@mantine/core'
import { useElementSize } from '@mantine/hooks'
import clsx from 'clsx'
import { ResizableWorkspace } from '@app/components/ResizableWorkspace'
import { t } from '@app/i18n'
import type { Course, Material } from '@app/lib/model'
import { useSharedRecords } from '@app/stores/shared-records'
import type { CourseEntry } from './course-entry'
import { CoursePageContext } from './course-page'
import { LmsHeader } from './LmsHeader'
import { LessonRail, SectionTabs } from './LmsOutlineNav'
import { LmsReader } from './LmsReader'
import { OutlineBar } from './OutlineBar'
import { OutlineContent } from './OutlineContent'
import { useCourseNotes } from './use-course-notes'
import { useCourseView } from './use-course-view'
import { useLmsReader } from './use-lms-reader'
import {
  useOutlineEntrance,
  useOutlineReading,
  useOutlineState,
} from './use-outline-reading'
import styles from './lms.module.scss'

const FilePopover = lazy(() =>
  import('./FilePopover').then((m) => ({ default: m.FilePopover }))
)

interface LmsWorkspaceProps {
  course: Course
  /** The course on LMS; undefined when it is not there. */
  lmsCourseId?: number
  /** Every course's materials. */
  materials: Material[]
  entry: CourseEntry
  active: boolean
  /** What the leftmost title row starts with. */
  start?: ReactNode
}

/** A course: its outline, and beside it what was opened from there. */
export function LmsWorkspace({
  course,
  lmsCourseId,
  materials,
  entry,
  active,
  start,
}: LmsWorkspaceProps) {
  const { deviceId, settings } = useSharedRecords()
  const key = `${deviceId}:${course.id}`
  const state = useOutlineState(key)
  const { opened, viewing } = state
  const [original, setOriginal] = useState(false)
  const { ref: workspaceRef, width } = useElementSize()
  const narrow = width > 0 && width < 640
  const readerOnly = narrow && viewing

  const view = useCourseView(course.id, materials, {
    active,
    original,
    query: state.query,
  })
  const reading = useOutlineReading(state, view)
  const reader = useLmsReader(state, reading, materials)
  const notes = useCourseNotes(course.id, view.sections, reader.open)
  useOutlineEntrance({ key, deviceId, entry, state, reading, view })

  const { pinned, paged, goLesson, stopScroll } = reading
  const { fileMenu } = reader
  return (
    <CoursePageContext value={{ course, lmsCourseId, entry, view, reader, original }}>
      <div
        className={clsx(
          styles.lmsWorkspace,
          narrow && styles.narrowReader,
          viewing && styles.viewing
        )}
        ref={workspaceRef}
      >
        <ResizableWorkspace
          id={`reading-${course.id}`}
          enabled={!narrow && Boolean(opened)}
          firstSize="44%"
          firstMin={220}
          secondMin={260}
        >
          <Stack component="aside" gap={0} mih={0} className={styles.lmsOutline}>
            <LmsHeader start={readerOnly ? undefined : start} />
            <Group gap={0} align="stretch" wrap="nowrap" flex={1} mih={0}>
              {paged && <LessonRail current={reading.lessonId} goLesson={goLesson} />}
              <Stack gap={0} flex={1} miw={0} mih={0}>
                <OutlineBar state={state} />
                {paged && (pinned.length > 0 || view.hasActivities) && (
                  <SectionTabs
                    sections={pinned}
                    hasActivities={view.hasActivities}
                    current={reading.shownId}
                    goLesson={goLesson}
                  />
                )}
                <ScrollArea
                  flex={1}
                  mih={0}
                  viewportRef={state.outline}
                  viewportProps={{
                    id: reading.outlineId,
                    onScroll: ({ currentTarget }) => {
                      reading.recordPosition(currentTarget)
                      reading.followScroll(currentTarget)
                    },
                  }}
                  // The person's own hand ends a scroll of the app's.
                  onPointerDown={stopScroll}
                  onKeyDown={stopScroll}
                  classNames={{
                    viewport: styles.lmsOutlineScroll,
                    content: styles.lmsOutlineContent,
                  }}
                >
                  {fileMenu && (
                    <Suspense fallback={null}>
                      <FilePopover key={fileMenu.url} {...fileMenu} />
                    </Suspense>
                  )}
                  <OutlineContent state={state} paged={paged} notes={notes} />
                </ScrollArea>
                {settings.lmsBilingualFilter && (
                  <Group variant="foot">
                    <Button variant="subtle" onClick={() => setOriginal(!original)}>
                      {t(original ? 'lms.usePreferredLanguage' : 'lms.showOriginal')}
                    </Button>
                  </Group>
                )}
              </Stack>
            </Group>
          </Stack>
          {opened && (
            <LmsReader
              opened={opened}
              active={active && (!narrow || viewing)}
              titleStart={readerOnly ? start : undefined}
              notes={notes}
            />
          )}
        </ResizableWorkspace>
      </div>
    </CoursePageContext>
  )
}
