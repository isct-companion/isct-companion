import { useDraggable, useDroppable } from '@dnd-kit/core'
import { ChevronDown } from 'lucide-react'
import type { ComponentPropsWithoutRef, ReactNode } from 'react'
import { Button, Text } from '@mantine/core'
import { useMergedRef } from '@mantine/hooks'
import type { SchoolSite } from '@app/generated/persistence'
import type { Side } from './site-tabs'
import styles from './web.module.scss'

interface TabButtonProps extends Pick<
  ComponentPropsWithoutRef<'button'>,
  'onClick' | 'onContextMenu'
> {
  label: string
  current: boolean
  /** It opens a menu of sites. */
  menu?: boolean
}

export function TabButton({ label, current, menu, ...props }: TabButtonProps) {
  return (
    <Button
      {...props}
      variant={current ? 'default' : 'subtle'}
      color="muted"
      px="space5"
      fw={600}
      // An open menu's tab names the site it holds as well.
      maw={menu && current ? 260 : 180}
      className={styles.webTab}
      classNames={{ section: styles.webTabSection }}
      rightSection={menu && <ChevronDown size={14} aria-hidden />}
      aria-current={current ? 'page' : undefined}
      aria-haspopup={menu ? 'menu' : undefined}
      title={label}
    >
      <Text component="span" inherit lh="sm" truncate>
        {label}
      </Text>
    </Button>
  )
}

interface TabSlotProps {
  site: SchoolSite
  folded: boolean
  dragging: boolean
  drop: Side | 'into' | undefined
  children: ReactNode
}

/** A tab's place in the row: what a drag picks up and drops on. The drag follows
 * the pointer, not the browser's own drag and drop: the app's page hands every
 * one of those to the shell, for files dropped on an assignment
 * (`use-file-drop`), and never hears where it goes. */
export function TabSlot({ site, folded, dragging, drop, children }: TabSlotProps) {
  const { setNodeRef: pick, listeners } = useDraggable({ id: site })
  const { setNodeRef: place } = useDroppable({ id: site, disabled: folded })
  return (
    <div
      className={styles.webTabSlot}
      {...listeners}
      ref={useMergedRef(pick, place)}
      data-folded={folded ? '' : undefined}
      data-dragging={dragging ? '' : undefined}
      data-drop={drop}
    >
      {children}
    </div>
  )
}
