import { combine } from '@atlaskit/pragmatic-drag-and-drop/combine'
import {
  draggable,
  dropTargetForElements,
} from '@atlaskit/pragmatic-drag-and-drop/element/adapter'
import {
  attachInstruction,
  type Operation,
} from '@atlaskit/pragmatic-drag-and-drop-hitbox/list-item'
import { ChevronDown } from 'lucide-react'
import { useEffect, useRef, type ComponentPropsWithoutRef, type ReactNode } from 'react'
import { Button, Text, TextInput, type ButtonProps } from '@mantine/core'
import { t } from '@app/i18n'
import styles from './web.module.scss'

interface TabButtonProps
  extends
    Pick<ButtonProps, 'leftSection'>,
    Pick<ComponentPropsWithoutRef<'button'>, 'onClick' | 'onContextMenu'> {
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
  tab: string
  group: boolean
  /** Not draggable while its name is typed: a drag there selects text. */
  fixed: boolean
  folded: boolean
  dragging: boolean
  drop: Operation | undefined
  children: ReactNode
}

/** A tab's place in the row: what a drag picks up and drops on. */
export function TabSlot({
  tab,
  group,
  fixed,
  folded,
  dragging,
  drop,
  children,
}: TabSlotProps) {
  const slot = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const element = slot.current
    if (!element || fixed) return
    return combine(
      draggable({
        element,
        getInitialData: () => ({ tab, group }),
      }),
      dropTargetForElements({
        element,
        getData: ({ input, source }) =>
          attachInstruction(
            { tab },
            {
              element,
              input,
              axis: 'horizontal',
              operations: {
                'reorder-before': 'available',
                'reorder-after': 'available',
                combine: group && !source.data.group ? 'available' : 'not-available',
              },
            }
          ),
      })
    )
  }, [tab, group, fixed])
  return (
    <div
      className={styles.webTabSlot}
      ref={slot}
      data-folded={folded ? '' : undefined}
      data-dragging={dragging ? '' : undefined}
      data-drop={drop}
    >
      {children}
    </div>
  )
}

interface GroupNameInputProps {
  name: string
  /** Without a name, the old one stays. */
  done: (name?: string) => void
}

/** A group's name typed in its place in the row: Enter or leaving keeps it,
 * Escape or an empty name keeps the old one. */
export function GroupNameInput({ name, done }: GroupNameInputProps) {
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    input.current?.focus()
    input.current?.select()
  }, [])
  return (
    <TextInput
      ref={input}
      size="xs"
      w={128}
      data-tab-name
      aria-label={t('web.tabs.groupName')}
      defaultValue={name}
      maxLength={40}
      onBlur={(event) => done(event.currentTarget.value.trim())}
      onKeyDown={(event) => {
        // The Enter that accepts a Japanese or Chinese conversion is not
        // the one that ends the name.
        if (event.nativeEvent.isComposing) return
        if (event.key === 'Enter') event.currentTarget.blur()
        if (event.key === 'Escape') done()
      }}
    />
  )
}
