import { Skeleton as Block } from '@mantine/core'
import clsx from 'clsx'
import { useRef } from 'react'
import { t } from '@app/i18n'
import styles from './Skeleton.module.scss'

interface SkeletonProps {
  shape?: 'row' | 'week'
  count?: number
  className?: string
}

/**
 * Grey placeholders in the shape of what is coming (slotledger
 * approach/loading-skeleton): rows for a list, blocks across five columns
 * for a week. Shown only while a view has nothing at all to draw; cached
 * content is drawn at once instead.
 */
export function Skeleton({ shape = 'row', count = 3, className }: SkeletonProps) {
  return (
    <div
      className={clsx(styles.skeleton, className)}
      data-shape={shape}
      role="status"
      aria-label={t('common.loading')}
    >
      {shape === 'week'
        ? Array.from({ length: 5 }, (_, column) => (
            <span key={column} className={styles.column}>
              {Array.from({ length: count }, (_, block) => (
                <Block
                  key={block}
                  height={56 + ((block + column) % 3) * 22}
                  radius="var(--radius-block)"
                  animate={false}
                />
              ))}
            </span>
          ))
        : Array.from({ length: count }, (_, row) => (
            <Block
              key={row}
              height={44}
              width={row % 2 ? '82%' : undefined}
              radius="md"
              animate={false}
            />
          ))}
    </div>
  )
}

/**
 * The class that fades content in when it replaces a skeleton; nothing when
 * the content was there from the start, so cached views never flash.
 */
export function useReveal(loading: boolean): string | undefined {
  const shown = useRef(false)
  if (loading) shown.current = true
  return !loading && shown.current ? styles.reveal : undefined
}
