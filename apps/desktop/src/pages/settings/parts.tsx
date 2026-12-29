import {
  Box,
  Button,
  Group,
  NavLink,
  Paper,
  Space,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import clsx from 'clsx'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import { createContext, use, useId, type ComponentProps, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { FormActions, InfoTip } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import styles from './settings.module.scss'

/** Where the page on screen puts its title: its column's row at the top of
 * the window. */
export const SettingsTitleHost = createContext<HTMLElement | null>(null)

interface SettingsHeaderProps {
  title: MessageKey
  description?: MessageKey
  /** Explained behind a "?" beside the title. */
  help?: MessageKey
  actions?: ReactNode
  /** The page this one was opened from. */
  back?: { title: MessageKey; open: () => void }
}

/** The page's title and its own controls, in the window's top row, and one
 * plain-language sentence about what the page is for. */
export function SettingsHeader({
  title,
  description,
  help,
  actions,
  back,
}: SettingsHeaderProps) {
  const host = use(SettingsTitleHost)
  return (
    <>
      {host &&
        createPortal(
          <>
            {back && (
              <Button
                variant="subtle"
                ms="-space4"
                leftSection={<ChevronLeft size={14} aria-hidden />}
                onClick={back.open}
              >
                {t(back.title)}
              </Button>
            )}
            <h2>{t(title)}</h2>
            {help && <InfoTip label={t(title)}>{t(help)}</InfoTip>}
            <Space flex={1} />
            {actions}
          </>,
          host
        )}
      {description && (
        <Text size="sm" c="muted" mt="space4" mb="space6">
          {t(description)}
        </Text>
      )}
    </>
  )
}

interface SettingsGroupProps {
  id?: string
  title?: MessageKey
  /** Under the title, before the rows: how to use what follows. */
  description?: ReactNode
  footer?: ReactNode
  children: ReactNode
  tone?: 'muted' | 'danger'
}

/** A titled block of rows, like a grouped list in system settings. `id` makes
 * it reachable from settings search. */
export function SettingsGroup({
  id,
  title,
  description,
  footer,
  children,
  tone = 'muted',
}: SettingsGroupProps) {
  return (
    <Box component="section" mb="spaceCard" data-setting={id}>
      {title && (
        <Title order={3} size="h4" c={tone} mt="space5" mb="space1">
          {t(title)}
        </Title>
      )}
      {description && (
        <Text size="sm" c="muted" mb="space4">
          {description}
        </Text>
      )}
      {children}
      {footer && (
        <Text size="sm" c="muted" mt="space4">
          {footer}
        </Text>
      )}
    </Box>
  )
}

interface RowProps {
  id?: string
  /** A catalog key; `titleText` instead holds text that is already final
   * (a date, a brand name). */
  title?: MessageKey
  titleText?: string
  hint?: ReactNode
  /** The setting's control; without one the row only says something. */
  children?: ReactNode
  group?: boolean
}

/**
 * One setting. `id` makes it reachable from settings search. A row with a
 * single control is a label, so clicking its title operates the control;
 * rows holding several controls (`group`) must not be.
 */
export function Row({ id, title, titleText, hint, children, group }: RowProps) {
  const labelId = useId()
  return (
    <Group
      {...(group
        ? { component: 'div', role: 'group', 'aria-labelledby': labelId }
        : { component: 'label' })}
      gap="space8"
      wrap="nowrap"
      className={styles.row}
      data-setting={id}
    >
      <Box flex={1} miw={0}>
        <Text component="b" id={labelId} display="block" fw={500}>
          {title ? t(title) : titleText}
        </Text>
        {hint && (
          <Text size="sm" c="muted">
            {hint}
          </Text>
        )}
      </Box>
      {children}
    </Group>
  )
}

interface LinkRowProps {
  id?: string
  title: MessageKey
  hint?: string
  open: () => void
}

/** A row that opens another page: all of it is the button. */
export function LinkRow({ id, title, hint, open }: LinkRowProps) {
  return (
    <NavLink
      component="button"
      classNames={{
        root: clsx(styles.row, styles.rowLink),
        description: styles.rowLinkHint,
      }}
      label={t(title)}
      description={hint}
      rightSection={<ChevronRight size={16} aria-hidden />}
      data-setting={id}
      onClick={open}
    />
  )
}

interface InlineEditorProps {
  saving?: boolean
  error?: ReactNode
  /** Another way out, at the start: delete, or the official value again. */
  secondary?: ReactNode
  onSubmit: ComponentProps<'form'>['onSubmit']
  onCancel: () => void
  children: ReactNode
}

/** The form that opens under what it edits: its fields, why it could not be
 * saved, and Cancel and Save at the end. */
export function InlineEditor({
  saving,
  error,
  secondary,
  onSubmit,
  onCancel,
  children,
}: InlineEditorProps) {
  return (
    <Paper withBorder className={styles.panel} p="space6" mt="space3" mb="space5">
      {/* What is missing shows in its field, not in the webview's bubble. */}
      <form noValidate onSubmit={onSubmit}>
        <Stack gap="space5">
          {children}
          <FormActions
            error={error}
            busy={saving}
            start={secondary}
            onCancel={onCancel}
          />
        </Stack>
      </form>
    </Paper>
  )
}
