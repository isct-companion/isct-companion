import { useState } from 'react'
import { BookOpen, ListChecks } from 'lucide-react'
import { EmptyState, Flex, Stack } from '@mantine/core'
import clsx from 'clsx'
import { KeptPage } from '@app/components/KeptPage'
import {
  ResizableWorkspace,
  WorkspaceSidebarToggle,
} from '@app/components/ResizableWorkspace'
import { ScrollColumn } from '@app/components/ScrollColumn'
import { TitleRow, TitlebarNav } from '@app/components/TitleRow'
import type { CourseEntry } from '@app/features/lms'
import type { SyncView } from '@app/generated/persistence'
import { useOpenHint } from '@app/hooks/use-open-hint'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import { useSharedRecords, type SharedRecords } from '@app/stores/shared-records'
import { LectureAssignments } from './LectureAssignments'
import { LectureFilters } from './LectureFilters'
import { LecturePane } from './LecturePane'
import { LectureRows } from './LectureRows'
import { lmsCourseOf } from './lms-course'
import { useFoldingList } from './use-folding-list'
import { useLectureList, type LectureListState } from './use-lecture-list'
import styles from './lectures.module.scss'

/** What Core may read again now that this page shows it. */
const openView = (
  lecture: CourseEntry | null,
  { courses, lmsCourses }: SharedRecords
): SyncView | null => {
  if (!lecture) return { kind: 'assignments' }
  const course = courses.find((item) => item.id === lecture.courseId)
  const record = course && lmsCourseOf(lmsCourses, course)
  return record ? { kind: 'course', lmsCourseId: record.lmsId } : null
}

interface ChooseHintProps {
  list: LectureListState
}

/** Asks for a choice; the list itself says when there is nothing to choose. */
function ChooseHint({ list }: ChooseHintProps) {
  if (list.mode === 'lectures')
    return list.lectures.length ? (
      <EmptyState icon={<BookOpen />} description={t('common.chooseACourse')} />
    ) : null
  // Hidden work is folded away, so it is nothing to choose.
  const anyWork = Object.entries(list.assignmentGroups ?? {}).some(
    ([group, ids]) => group !== 'hiddenIds' && ids.length > 0
  )
  return anyWork ? (
    <EmptyState icon={<ListChecks />} description={t('lectures.chooseAnAssignment')} />
  ) : null
}

interface LectureWorkspacePageProps {
  active: boolean
  todayTerm: TermId
  /** The lecture the address names, or named when the page was last shown. */
  lecture: CourseEntry | null
  railHovered: boolean
}

/** Lecture Desk: the lectures or their assignments beside the open lecture. */
export function LectureWorkspacePage({
  active,
  todayTerm,
  lecture,
  railHovered,
}: LectureWorkspacePageProps) {
  const records = useSharedRecords()
  const known = records.courses.some((course) => course.id === lecture?.courseId)
  const entry = known ? lecture : null
  const folding = useFoldingList(active, railHovered)
  const list = useLectureList({ active, todayTerm, entry })
  useOpenHint(openView(lecture, records))

  // The two most recent lectures stay mounted so switching back is instant.
  const [recent, setRecent] = useState<CourseEntry[]>([])
  if (entry && recent.at(-1) !== entry)
    setRecent(
      [...recent.filter((item) => item.courseId !== entry.courseId), entry].slice(-2)
    )

  const choose = (courseId: string, assignmentId?: string) => {
    folding.hide()
    list.choose(courseId, assignmentId)
  }

  const listing = { list, choose }
  const sidebarToggle = (
    <WorkspaceSidebarToggle
      splitter={folding.splitter}
      collapsed={folding.collapsed}
      controls="lecture-sidebar"
      onToggle={folding.reset}
    />
  )
  // With the list folded away the content column is first after the rail,
  // so its title row starts with Back, Forward and the sidebar button.
  const contentStart = folding.collapsed ? (
    <TitlebarNav sidebar={sidebarToggle} />
  ) : undefined

  return (
    <Flex
      className={styles.lectureDesk}
      pos="relative"
      w="100%"
      h="100%"
      mih={0}
      data-sidebar-collapsed={folding.collapsed}
      data-sidebar-floating={folding.floating}
      onKeyDown={folding.hideOnEscape}
    >
      <ResizableWorkspace
        id="lectures"
        enabled
        firstSize={220}
        firstCollapsible
        splitterRef={folding.splitter}
        onFirstCollapse={folding.setCollapsed}
        firstMin={210}
        firstMax="45%"
        secondMin="45%"
      >
        <ScrollColumn
          component="nav"
          id="lecture-sidebar"
          className={styles.lectureList}
          aria-label={t('common.lectures')}
          {...folding.listProps}
          head={
            <>
              {/* Folded, the content's title row carries these buttons. */}
              {!folding.collapsed && (
                <TitleRow nav sidebar={sidebarToggle}>
                  <h1>{t('common.lectures')}</h1>
                </TitleRow>
              )}
              <LectureFilters list={list} />
            </>
          }
        >
          <Stack gap="space1" px="space3" pb="space5">
            {list.mode === 'assignments' ? (
              <LectureAssignments {...listing} selected={entry?.assignmentId} />
            ) : (
              <LectureRows {...listing} selected={entry?.courseId} />
            )}
          </Stack>
        </ScrollColumn>
        <Stack variant="column" gap={0} className={styles.lectureContent}>
          {!entry && (
            <>
              <TitleRow>{contentStart}</TitleRow>
              <ChooseHint list={list} />
            </>
          )}
          {recent.map((item) => {
            const shown = item.courseId === entry?.courseId
            return (
              <div
                className={clsx(
                  styles.lectureSlot,
                  list.entering === item.courseId && styles.entering
                )}
                key={item.courseId}
                hidden={!shown}
                onAnimationEnd={list.endEntrance}
              >
                {/* Its own overlay layer, so a course's popovers hide with it
                    when another course takes the pane. */}
                <KeptPage visible={active && shown}>
                  <LecturePane
                    entry={item}
                    active={active && shown}
                    start={shown ? contentStart : undefined}
                  />
                </KeptPage>
              </div>
            )
          })}
        </Stack>
      </ResizableWorkspace>
    </Flex>
  )
}
