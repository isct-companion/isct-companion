import { useEffect } from 'react'
import { scheduleAnswers } from '@app/api/core-query'
import { nowIso, tokyoToday, wallNow } from '@app/lib/clock'
import { useViewQuery } from '@app/api/view-query'

/** Core's Today, read again when Core says it next changes. `agenda` is only
 * today's; just after midnight `latest` may still be yesterday's. */
export function useTodayAgenda() {
  const { value, error, pending, retry } = useViewQuery(['schedule', 'todayAgenda'], () =>
    scheduleAnswers([{ kind: 'todayAgenda', date: null, now: nowIso() }])
  )
  const latest = value?.[0]
  const today = tokyoToday()
  const nextBoundary = latest?.nextBoundary
  useEffect(() => {
    if (pending || error || !retry || !nextBoundary) return
    const timer = setTimeout(retry, Math.max(0, Date.parse(nextBoundary) - wallNow()))
    return () => clearTimeout(timer)
  }, [error, nextBoundary, pending, retry])
  return {
    today,
    agenda: latest?.today === today ? latest : undefined,
    latest,
    error,
    pending,
    retry,
  }
}
