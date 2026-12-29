import type { ReactElement, ReactNode } from 'react'
import {
  BookOpen,
  CalendarDays,
  ClipboardPen,
  Globe,
  House,
  Info,
  SlidersHorizontal,
  Wrench,
} from 'lucide-react'
import { AppShell, NavLink, Stack, Tooltip } from '@mantine/core'
import { t, type MessageKey } from '@app/i18n'
import type { Page } from '@app/lib/route-contract'
import { railPageOrder, shortcutHint } from '@app/platform/shortcuts'
import { nativeOs, nativeTools } from '@app/api/desktop-bridge'
import styles from './app-rail.module.scss'

/** The rail pages this build shows: Tools only where it has any. */
export const railPages = () =>
  railPageOrder.filter((p) => p !== 'tools' || nativeTools().length > 0)

// Home orients (today and the week); Lectures is where a course is studied.
const icons: Record<Page, ReactElement> = {
  timetable: <CalendarDays aria-hidden />,
  home: <House aria-hidden />,
  lectures: <BookOpen aria-hidden />,
  web: <Globe aria-hidden />,
  tools: <Wrench aria-hidden />,
  pastExams: <ClipboardPen aria-hidden />,
  settings: <SlidersHorizontal aria-hidden />,
  about: <Info aria-hidden />,
}

const names: Record<Page, MessageKey> = {
  home: 'common.today',
  timetable: 'common.timetable',
  lectures: 'common.lectures',
  web: 'common.web',
  tools: 'common.tools',
  // Named for what people would not expect to find here; the exams
  // themselves also show on Today and in the timetable.
  pastExams: 'examShare.title',
  settings: 'common.settings',
  about: 'settings.main.about',
}

interface AppRailProps {
  page: Page
  open: (page: Page) => void
  setLecturesHovered: (hovered: boolean) => void
  children: ReactNode
}

/** The window's left rail: the pages, then Settings, About and `children`. */
export function AppRail({ page, open, setLecturesHovered, children }: AppRailProps) {
  const link = (p: Page) => {
    const name = t(names[p])
    const hint = shortcutHint(p, nativeOs())
    const hovered = p === 'lectures' ? setLecturesHovered : undefined
    return (
      <Tooltip key={p} position="right" label={hint ? `${name} (${hint})` : name}>
        <NavLink
          component="button"
          className={styles.railLink}
          color="accent"
          noWrap={false}
          active={page === p}
          aria-current={page === p ? 'page' : undefined}
          label={name}
          leftSection={icons[p]}
          onClick={() => open(p)}
          onPointerEnter={() => hovered?.(true)}
          onPointerLeave={() => hovered?.(false)}
          onFocus={() => hovered?.(true)}
          onBlur={() => hovered?.(false)}
        />
      </Tooltip>
    )
  }
  return (
    <AppShell.Navbar
      className={styles.rail}
      px="space4"
      pb="space5"
      aria-label={t('app.pages')}
    >
      <AppShell.Section component={Stack} gap="space2" grow>
        {railPages().map(link)}
      </AppShell.Section>
      <AppShell.Section component={Stack} gap="space2">
        {(['settings', 'about'] as const).map(link)}
        {children}
      </AppShell.Section>
    </AppShell.Navbar>
  )
}
