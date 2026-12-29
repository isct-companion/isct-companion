import { useEffect, useState } from 'react'
import { useInViewport } from '@mantine/hooks'
import { Badge } from '@mantine/core'
import { useSettings } from '@app/stores/settings'
import type { TaskDeadlineView } from '@app/generated/persistence'
import { countdownText } from '@app/lib/deadline-text'
import { formatJst } from '@app/lib/civil-date'
import { t } from '@app/i18n'
import { scheduleQuery } from '@app/api/core-query'
import { wallNow, nowIso } from '@app/lib/clock'
import { type BadgeColor } from '@app/components/ui'

const toneOf = (view: TaskDeadlineView, finished: boolean) => {
  if (finished) return 'done'
  return view.state === 'overdue' ? 'overdue' : view.countdownTone
}

const dueRole = (tone: string): BadgeColor => {
  if (tone === 'done') return 'ok'
  if (tone === 'overdue' || tone === 'urgent') return 'danger'
  return tone === 'soon' ? 'warn' : 'muted'
}

interface DueChipProps {
  due: TaskDeadlineView
  /** What to say instead once nothing is left to do. */
  finished?: string
  /** Whole days only while days are left: the date stands beside it. */
  brief?: boolean
}

/** Core supplies each display and its next refresh instant. */
export function DueChip({ due, finished, brief = false }: DueChipProps) {
  const { locale } = useSettings()
  const { ref, inViewport } = useInViewport()
  const [refresh, setRefresh] = useState<{
    initial: TaskDeadlineView
    view: TaskDeadlineView
  }>()
  const view = refresh?.initial === due ? refresh.view : due
  useEffect(() => {
    if (finished || !inViewport || !view.nextChangeAt) return
    let cancelled = false
    const timer = setTimeout(
      () => {
        void scheduleQuery({
          kind: 'deadlineDisplay',
          at: view.at,
          now: nowIso(),
        }).then(
          (next) => {
            if (!cancelled) setRefresh({ initial: due, view: next })
          },
          () => undefined
        )
      },
      Math.max(1, Date.parse(view.nextChangeAt) - wallNow())
    )
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [due, finished, inViewport, view])

  const tone = toneOf(view, Boolean(finished))
  return (
    <Badge
      ref={ref}
      component="time"
      color={dueRole(tone)}
      data-due={tone}
      title={t('course.dueDate', {
        date: formatJst(view.at, locale, {
          date: true,
          time: true,
        }),
      })}
    >
      {finished ?? countdownText(view, locale, brief)}
    </Badge>
  )
}
