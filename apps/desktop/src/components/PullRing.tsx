import { RingProgress, Loader } from '@mantine/core'
import { t } from '@app/i18n'
import type { PageProgress } from '@app/api/sync'

interface PullRingProps {
  value: number
  size?: number
}

/** A run's progress as a small determinate ring (0–100). */
export function PullRing({ value, size = 18 }: PullRingProps) {
  const clamped = Math.max(0, Math.min(100, Math.round(value)))
  return (
    <RingProgress
      size={size}
      thickness={Math.max(2, Math.round(size / 7))}
      roundCaps
      sections={[{ value: clamped, color: 'accent' }]}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={clamped}
      aria-label={`${clamped}%`}
    />
  )
}

interface SyncRingProps {
  progress: NonNullable<PageProgress>
  size?: number
}

/** A page's sync progress: the ring only when Core knows the size, a small
 * spinner otherwise. */
export function SyncRing({ progress, size = 18 }: SyncRingProps) {
  return progress.total !== null ? (
    <PullRing value={(100 * progress.done) / Math.max(progress.total, 1)} size={size} />
  ) : (
    <Loader />
  )
}

/** "4 / 9" for a run of known size, "Updating…" otherwise. */
export const progressLabel = (progress: NonNullable<PageProgress>) =>
  progress.total !== null
    ? `${progress.done} / ${progress.total}`
    : t('pullRing.updating')
