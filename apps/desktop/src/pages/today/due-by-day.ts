import type { TaskView } from '@app/api/core-query'
import { jstClock, tokyoDate } from '@app/lib/civil-date'
import type { SharedRecords } from '@app/stores/shared-records'

export interface DueItem {
  id: string
  title: string
  at: Date
  time: string
  color?: string
  late: boolean
}

/** The work still open, by the day in Tokyo it is due, the earliest first. */
export const dueByDay = (
  tasks: TaskView | undefined,
  { assignments, courses }: Pick<SharedRecords, 'assignments' | 'courses'>
) => {
  const items = (tasks?.todayIds ?? []).flatMap((id): DueItem[] => {
    const deadline = tasks?.deadlines?.[id]
    const assignment = assignments.find((item) => item.id === id)
    if (!deadline || !assignment) return []
    const at = new Date(deadline.at)
    return [
      {
        id,
        title: assignment.title,
        at,
        time: jstClock(at).replace(/^0/, ''),
        color: courses.find((course) => course.id === assignment.courseId)?.color,
        late: deadline.state === 'overdue',
      },
    ]
  })
  const days = new Map<string, DueItem[]>()
  for (const item of items.sort((a, b) => a.at.getTime() - b.at.getTime())) {
    const day = tokyoDate(item.at)
    days.set(day, [...(days.get(day) ?? []), item])
  }
  return days
}
