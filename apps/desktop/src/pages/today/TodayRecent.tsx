import type { CSSProperties } from 'react'
import { Button, Group, NavLink, ScrollArea, Stack, Text, Title } from '@mantine/core'
import { t } from '@app/i18n'
import { CourseMark } from '@app/features/courses/CourseRow'
import { useOpenPage } from '@app/features/navigation'
import type { RecentItem } from '@app/generated/persistence'
import { attempt } from '@app/stores/notifications'
import { recentActions } from '@app/stores/session-actions'
import { useOpenItem } from './use-open-item'
import styles from './today.module.scss'

const idOf = (item: RecentItem) =>
  item.type === 'grade' ? item.assignmentId : item.materialId

interface TodayRecentProps {
  items: readonly RecentItem[]
}

/** The new grades and materials under the week, a row each, all in one list
 * that scrolls. A row opens what it names. */
export function TodayRecent({ items }: TodayRecentProps) {
  if (items.length === 0) return null
  return (
    <Stack
      component="section"
      gap={0}
      className={styles.weekFeed}
      aria-label={t('today.new')}
      style={{ '--items': items.length } as CSSProperties}
    >
      <Group
        component="header"
        justify="space-between"
        wrap="nowrap"
        flex="none"
        h="var(--head)"
        px="space6"
      >
        <Title order={2} size="h4" c="muted">
          {t('today.new')} · {items.length}
        </Title>
        <Button variant="subtle" onClick={() => attempt(recentActions.markAllSeen())}>
          {t('today.markAllAsRead')}
        </Button>
      </Group>
      <ScrollArea scrollbars="y">
        <Stack component="ul" gap={0} px="space3" pb="space3">
          {items.map((item) => (
            <li key={`${item.type}:${idOf(item)}`}>
              <RecentRow item={item} />
            </li>
          ))}
        </Stack>
      </ScrollArea>
    </Stack>
  )
}

interface RecentRowProps {
  item: RecentItem
}

function RecentRow({ item }: RecentRowProps) {
  const { openLecture } = useOpenPage()
  const { openAssignment } = useOpenItem()
  const grade = item.type === 'grade'
  const open = () => {
    attempt(recentActions.markSeen(item.type, idOf(item)))
    if (item.type === 'grade') openAssignment(item.assignmentId)
    else openLecture(item.courseId)
  }
  return (
    <NavLink
      component="button"
      type="button"
      h="var(--row)"
      px="space3"
      style={{ '--course': item.color } as CSSProperties}
      leftSection={<CourseMark />}
      label={
        <Group component="span" gap="spaceRowGap" wrap="nowrap" fz="sm">
          <Text component="span" inherit truncate flex={1}>
            {grade ? [item.title, item.grade].filter(Boolean).join(' · ') : item.title}
          </Text>
          <Text component="span" inherit truncate w="32%" c="muted">
            {item.courseTitle}
          </Text>
        </Group>
      }
      rightSection={
        <Text size="xs" w="4.5em" ta="right" c={grade ? 'ok' : 'muted'}>
          {t(grade ? 'common.graded' : 'today.material')}
        </Text>
      }
      onClick={open}
    />
  )
}
