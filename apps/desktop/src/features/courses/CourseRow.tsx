import { Group, NavLink, Text } from '@mantine/core'
import type { CSSProperties, ReactNode } from 'react'
import { ContextMenu, type MenuAction } from '@app/components/ui'
import styles from './course-row.module.scss'

/** The square that says a row belongs to a course (slotledger
 * approach/course-colour-tokens), in the `--course` of whatever holds it. */
export const CourseMark = ({ outlined }: { outlined?: boolean }) => (
  <span className={styles.courseMark} data-outlined={outlined || undefined} aria-hidden />
)

interface CourseRowProps {
  kind: 'lecture' | 'exam' | 'assignment' | 'hidden'
  title: string
  meta?: ReactNode
  /** Further lines, each a `Text`. */
  notes?: ReactNode
  color?: string | null
  selected?: boolean
  /** Under way: its line of facts takes the accent. */
  now?: boolean
  /** How the work stands; `closed` fades a row that no longer matters. */
  tone?: 'done' | 'missed' | 'closed'
  trailing?: ReactNode
  /** The right-click menu. */
  actions?: readonly MenuAction[]
  /** Opening it unfolds what stands under it; true while that shows. */
  expanded?: boolean
  onOpen?: () => void
}

/**
 * One course's lecture, exam or assignment in a list. The row opens it;
 * what stands at its end may be a button of its own.
 */
export function CourseRow({
  kind,
  title,
  meta,
  notes,
  color,
  selected,
  now,
  tone,
  trailing,
  actions = [],
  expanded,
  onOpen,
}: CourseRowProps) {
  const text = {
    label: title,
    description: (
      <>
        {meta && (
          <Text inherit truncate c={now ? 'accent' : undefined}>
            {meta}
          </Text>
        )}
        {notes}
      </>
    ),
    leftSection: <CourseMark />,
  }
  return (
    <ContextMenu actions={actions}>
      <Group
        className={styles.courseRow}
        gap={0}
        wrap="nowrap"
        data-course-row={kind}
        data-selected={selected || undefined}
        data-tone={tone}
        style={{ '--course': color } as CSSProperties}
      >
        {onOpen ? (
          <NavLink
            component="button"
            type="button"
            className={styles.open}
            aria-current={selected ? 'true' : undefined}
            aria-expanded={expanded}
            onClick={onOpen}
            {...text}
          />
        ) : (
          <NavLink component="div" className={styles.open} {...text} />
        )}
        {trailing && <div className={styles.trailing}>{trailing}</div>}
      </Group>
    </ContextMenu>
  )
}
