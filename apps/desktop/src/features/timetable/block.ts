import type { MenuAction } from '@app/components/ui'
import type { GridSlot, SessionMark } from '@app/generated/persistence'
import type { Alternation } from '@app/lib/model'

/** One course, event or exam on the grid. */
export interface Block {
  key: string
  id: string
  kind: 'course' | 'event' | 'exam'
  date?: string
  termId?: string
  title: string
  subtitle?: string
  roomLabel: string
  startTime: string
  endTime: string
  color: string
  conflict?: boolean
  dim?: boolean
  cancelled?: boolean
  periods?: [number, number]
  conflictWith?: string[]
  overridden?: boolean
  alternation?: Alternation
  /** An exam block the user marked as a quiz. */
  quiz?: boolean
  /** The school changed what the person had changed (Core `sourceChanged`). */
  sourceChanged?: boolean
  /** The review of the change to this class that waits (`SessionReview`). */
  review?: string | null
  roomEditable?: boolean
  /** Core's usual rooms of the course, set on an exam held elsewhere. */
  usualRoom?: string | null
  /** A course only planned for the block's quarter: drawn as an outline. */
  planned?: boolean | null
  /** Core's place for the block on the period grid (`GridSlot`). */
  grid?: GridSlot | null
  /** Core's current mark for the session menu; absent when it takes none. */
  mark?: SessionMark | null
}

/** One entry of a block's right-click menu; `current` when the block
 * already is what the action sets. */
export type BlockAction = MenuAction

export interface BlockHalf {
  block: Block
  side?: 'left' | 'right'
}

/**
 * A shared 演習・実験 block as its two courses, exercise on the left, so
 * each half names and opens its own course. Other blocks stay whole.
 */
export const blockHalves = (block: Block): BlockHalf[] => {
  const pair = block.alternation?.pair
  if (pair?.length !== 2) return [{ block }]
  return pair.map((course, index) => ({
    block: {
      ...block,
      key: course.key,
      id: course.courseId,
      title: course.title,
      subtitle: course.code,
      roomLabel: course.roomLabel,
      color: course.color,
      review: course.review,
      sourceChanged: course.sourceChanged,
      startTime: course.startTime,
      endTime: course.endTime,
    },
    side: index ? 'right' : 'left',
  }))
}
