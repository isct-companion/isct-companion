import { useMemo, type ReactNode } from 'react'
import { ArrowLeft, ArrowRight } from 'lucide-react'
import { useLocation, useNavigate, useNavigationType } from 'react-router'
import { ActionIcon, Group, Tooltip } from '@mantine/core'
import clsx from 'clsx'
import { t } from '@app/i18n'
import styles from './title-row.module.scss'

/** The history position react-router keeps in `history.state.idx`. */
const historyIndex = () => (window.history.state as { idx?: number } | null)?.idx ?? 0

/** The furthest history entry Forward can reach. The browser does not expose
 * the length of the forward stack, so it is tracked here: a push drops the
 * entries after it, going back keeps them. Module state, because every page
 * mounts its own title row. */
let furthest = 0

/** Whether Back and Forward have somewhere to go from the current entry. */
function useHistoryEnds() {
  const location = useLocation()
  const type = useNavigationType()
  // location.key changes with every navigation, Back and Forward included.
  return useMemo(() => {
    const index = historyIndex()
    furthest = type === 'PUSH' ? index : Math.max(furthest, index)
    return { back: index > 0, forward: index < furthest }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [location.key, type])
}

interface TitlebarNavProps {
  sidebar?: ReactNode
}

/** Back and Forward through the pages the person visited, as in Codex and
 * Safari: the first buttons after the traffic lights. */
export function TitlebarNav({ sidebar }: TitlebarNavProps) {
  const navigate = useNavigate()
  const ends = useHistoryEnds()
  return (
    <Group
      className={styles.titlebarNav}
      gap="space1"
      wrap="nowrap"
      flex="none"
      me="space2"
    >
      <Tooltip label={t('common.back')}>
        <ActionIcon
          aria-label={t('common.back')}
          disabled={!ends.back}
          onClick={() => void navigate(-1)}
        >
          <ArrowLeft size={17} />
        </ActionIcon>
      </Tooltip>
      <Tooltip label={t('common.forward')}>
        <ActionIcon
          aria-label={t('common.forward')}
          disabled={!ends.forward}
          onClick={() => void navigate(1)}
        >
          <ArrowRight size={17} />
        </ActionIcon>
      </Tooltip>
      {sidebar}
    </Group>
  )
}

interface TitleRowProps {
  nav?: boolean
  sidebar?: ReactNode
  className?: string
  children?: ReactNode
}

/**
 * One column's header in the window's top row (`--titlebar`): its title
 * and its own controls, where a Mac app keeps its toolbar. The first column
 * after the rail also carries Back, Forward and the sidebar button
 * (`nav`). Anything in the row that is not a control moves the window:
 * "deep" lets the title text and spacers drag too, while buttons, inputs and
 * links keep their clicks (Tauri's drag script skips interactive elements).
 */
export function TitleRow({ nav, sidebar, className, children }: TitleRowProps) {
  return (
    <Group
      component="header"
      className={clsx(styles.titleRow, className)}
      gap="space3"
      wrap="nowrap"
      flex="none"
      h="var(--titlebar)"
      miw={0}
      data-title-row
      data-tauri-drag-region="deep"
    >
      {nav && <TitlebarNav sidebar={sidebar} />}
      {children}
    </Group>
  )
}
