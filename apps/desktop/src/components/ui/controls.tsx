import {
  Button,
  CloseButton,
  Collapse,
  Pill,
  Text,
  TextInput,
  type PillProps,
  type TextInputProps,
} from '@mantine/core'
import { useDisclosure } from '@mantine/hooks'
import clsx from 'clsx'
import { ChevronDown, ChevronRight, Search } from 'lucide-react'
import type { ComponentProps, ReactNode } from 'react'
import { t } from '@app/i18n'
import styles from './controls.module.scss'

interface FoldToggleProps {
  open: boolean
  onToggle: () => void
  className?: string
  children: ReactNode
}

/** A text button that folds and unfolds the rows under it. */
export function FoldToggle({ open, onToggle, className, children }: FoldToggleProps) {
  const Glyph = open ? ChevronDown : ChevronRight
  return (
    <Button
      variant="subtle"
      className={clsx(styles.fold, className)}
      aria-expanded={open}
      leftSection={<Glyph size={14} aria-hidden />}
      onClick={onToggle}
    >
      {children}
    </Button>
  )
}

interface ListSectionProps extends Omit<ComponentProps<'section'>, 'onToggle'> {
  heading: ReactNode
  open?: boolean
  onToggle?: () => void
}

/** A named part of a list; `onToggle` makes its name fold the rows. */
export function ListSection({
  heading,
  open = true,
  onToggle,
  className,
  children,
  ...props
}: ListSectionProps) {
  return (
    <section {...props} className={clsx(styles.section, className)}>
      {onToggle ? (
        <FoldToggle open={open} onToggle={onToggle}>
          {heading}
        </FoldToggle>
      ) : (
        <Text component="h3" size="sm" fw={600} c="muted" px="space6" pb="space2">
          {heading}
        </Text>
      )}
      {open && children}
    </section>
  )
}

interface DisclosureProps {
  label: ReactNode
  className?: string
  /** Keeps what is folded in the page, for whoever looks it up there. */
  keepMounted?: boolean
  children: ReactNode
}

/** Rarely needed content, folded under a text button until asked for. */
export function Disclosure({ label, className, keepMounted, children }: DisclosureProps) {
  const [open, { toggle }] = useDisclosure(false)
  return (
    <div className={className} data-disclosure>
      <FoldToggle open={open} onToggle={toggle}>
        {label}
      </FoldToggle>
      <Collapse expanded={open} keepMounted={keepMounted}>
        {children}
      </Collapse>
    </div>
  )
}

interface MoreToggleProps {
  open: boolean
  count: number
  label?: string
  className?: string
  onToggle: () => void
}

/** The button under a list that shows its first rows: "N more" (or
 * `label`) folded, "Show less" open. */
export function MoreToggle({ open, count, label, className, onToggle }: MoreToggleProps) {
  return (
    <Button
      variant="subtle"
      className={clsx(styles.fold, className)}
      aria-expanded={open}
      onClick={onToggle}
    >
      {open ? t('common.showLess') : (label ?? t('common.countMore', { count }))}
    </Button>
  )
}

interface SearchInputProps extends Omit<
  TextInputProps,
  'value' | 'onChange' | 'type' | 'rightSection' | 'classNames'
> {
  value: string
  onChange: (value: string) => void
  classNames?: { input?: string }
}

/** The one search field: a magnifier while empty, a clear button once typed
 * in, and Escape clears it too. */
export function SearchInput({
  value,
  onChange,
  onKeyDown,
  classNames,
  ...props
}: SearchInputProps) {
  return (
    <TextInput
      {...props}
      type="search"
      value={value}
      classNames={{ input: clsx(styles.search, classNames?.input) }}
      onChange={(event) => onChange(event.currentTarget.value)}
      onKeyDown={(event) => {
        onKeyDown?.(event)
        if (!event.defaultPrevented && event.key === 'Escape' && value) {
          event.preventDefault()
          onChange('')
        }
      }}
      rightSection={
        value ? (
          <CloseButton
            size="sm"
            aria-label={t('common.clear')}
            onClick={() => onChange('')}
          />
        ) : (
          <Search size={14} aria-hidden />
        )
      }
    />
  )
}

interface RemovablePillProps extends Omit<
  PillProps,
  'withRemoveButton' | 'removeButtonProps' | 'disabled'
> {
  component?: 'li'
  removeLabel: string
  disabled?: boolean
}

/** A chosen entry with a button that takes it out. Mantine leaves that button
 * out of the tab order, for inputs whose Backspace does the same; here it is
 * often the only way. */
export const RemovablePill = ({
  removeLabel,
  disabled,
  ...props
}: RemovablePillProps) => (
  <Pill
    {...props}
    withRemoveButton
    removeButtonProps={{
      disabled,
      tabIndex: 0,
      'aria-hidden': false,
      'aria-label': removeLabel,
    }}
  />
)
