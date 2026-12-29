import { ArrowUpRight, type LucideIcon } from 'lucide-react'
import { Button } from '@mantine/core'
import styles from './place-button.module.scss'

interface PlaceButtonProps {
  icon: LucideIcon
  label: string
  title?: string
  /** Whether what it opens is on screen, for a place beside this row. */
  pressed?: boolean
  /** It opens on another page instead of beside this row. */
  leaves?: boolean
  open: () => void
}

/** One place a course is open at (Lectures, its past exams, LMS …), with the
 * icon that place has elsewhere. An arrow after the name says it leaves this
 * page. Where the row is narrow, its own CSS hides `data-place-label` and
 * keeps the icon; the full name stays as the label and tooltip. */
export function PlaceButton({
  icon: Icon,
  label,
  title = label,
  pressed,
  leaves,
  open,
}: PlaceButtonProps) {
  return (
    <Button
      variant="subtle"
      className={styles.place}
      data-place
      leftSection={<Icon size={14} aria-hidden />}
      aria-label={title}
      aria-pressed={pressed}
      title={title}
      onClick={open}
    >
      <span className={styles.label} data-place-label>
        {label}
        {leaves && <ArrowUpRight size={12} aria-hidden />}
      </span>
    </Button>
  )
}
