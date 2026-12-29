import { useState } from 'react'
import { ChevronDown, ChevronRight, Megaphone } from 'lucide-react'
import { Group, ScrollArea, Stack, Text, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import {
  AnnouncementBody,
  AnnouncementClose,
  AnnouncementIcon,
} from '@app/features/announcements/AnnouncementBanners'
import { MoreToggle } from '@app/components/ui'
import type { AnnouncementView } from '@app/generated/persistence'
import { t } from '@app/i18n'
import styles from './today.module.scss'

/** How many show before the rest fold: more would push the day down. */
const SHOWN = 2

const cell = { gap: 'space4', wrap: 'nowrap', flex: 1, miw: 0 } as const

interface NoticeProps {
  item: AnnouncementView
}

/** One announcement as a strip. Most only have something to say, and say it
 * here in full; one with more text than two lines, or a link, opens in
 * place. */
function Notice({ item }: NoticeProps) {
  const [clipped, setClipped] = useState(false)
  const [reading, setReading] = useState(false)
  // A ref, not an effect: the strip turning into a button remounts the text,
  // and the new node has to be the one measured.
  const measured = (node: HTMLElement | null) => {
    if (!node) return
    const measure = () => setClipped(node.scrollHeight > node.clientHeight)
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(node)
    return () => observer.disconnect()
  }
  const line = (
    <>
      <AnnouncementIcon severity={item.severity} />
      <Text
        component="span"
        size="sm"
        lineClamp={2}
        flex={1}
        miw={0}
        ref={reading ? undefined : measured}
      >
        <b>{item.title}</b>
        {!reading && (
          <>
            {'\u2002'}
            <Text component="span" inherit c="muted">
              {item.body}
            </Text>
          </>
        )}
      </Text>
    </>
  )
  const Chevron = reading ? ChevronDown : ChevronRight
  return (
    <article className={styles.noticeRow} data-severity={item.severity}>
      <Group gap="space4" wrap="nowrap" className={styles.noticeLine}>
        {clipped || reading || item.action ? (
          <Group
            component={UnstyledButton}
            {...cell}
            className={styles.noticeToggle}
            aria-expanded={reading}
            onClick={() => setReading((value) => !value)}
          >
            {line}
            <Chevron size={14} aria-hidden />
          </Group>
        ) : (
          <Group {...cell}>{line}</Group>
        )}
        <AnnouncementClose item={item} className={styles.noticeClose} />
      </Group>
      {reading && (
        <Stack gap="space3" className={styles.noticeBody}>
          <AnnouncementBody item={item} />
        </Stack>
      )}
    </article>
  )
}

interface TodayNoticesProps {
  items: readonly AnnouncementView[]
}

/** The announcements that are not critical, over the next class. The place
 * stays when there are none, so people know where they will appear. */
export function TodayNotices({ items }: TodayNoticesProps) {
  const [all, setAll] = useState(false)
  if (items.length === 0)
    return (
      <Group component="p" {...cell} className={clsx(styles.noticeRow, styles.none)}>
        <Megaphone size={16} aria-hidden />
        {t('today.noNotices')}
      </Group>
    )
  return (
    <Stack
      component="section"
      gap="space2"
      align="flex-start"
      mb="space4"
      aria-label={t('today.notices')}
    >
      {/* However many there are, or however long the one opened, the class and
          the work stay on screen: past this height the notices scroll. */}
      <ScrollArea.Autosize
        w="100%"
        mah="calc(min(40vh, 240px * var(--text)))"
        scrollbars="y"
      >
        <Stack gap="space2">
          {(all ? items : items.slice(0, SHOWN)).map((item) => (
            <Notice key={item.id} item={item} />
          ))}
        </Stack>
      </ScrollArea.Autosize>
      {items.length > SHOWN && (
        <MoreToggle
          open={all}
          count={items.length - SHOWN}
          label={t('announcements.more', { count: items.length - SHOWN })}
          onToggle={() => setAll((value) => !value)}
        />
      )}
    </Stack>
  )
}
