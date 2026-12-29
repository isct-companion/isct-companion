import type { ComponentProps, ReactNode } from 'react'
import { Box, Button, Chip, Group, Stack, Text } from '@mantine/core'
import { confirmAction } from '@app/components/confirm'
import { Drawer, FormActions } from '@app/components/ui'
import { dayNames, dayShort } from '@app/features/timetable/timetable'
import type { useFormGuard } from '@app/hooks/use-submission-guard'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'

interface EditorDrawerProps {
  title: string
  term: TermId
  width: number
  busy: boolean
  /** What Core finds wrong with the form, or why a save failed. */
  error: ReactNode
  /** The form's `useFormGuard`, which deleting goes through too. */
  run: ReturnType<typeof useFormGuard>
  onClose: () => void
  onSubmit: ComponentProps<'form'>['onSubmit']
  /** Deleting, at the far end from the form's own actions. */
  danger?: {
    label: string
    question: string
    /** What else goes with it, said before the person confirms. */
    hint?: string
    confirm: string
    run: () => Promise<unknown>
  }
  children: ReactNode
}

/** The frame of the course and event forms. */
export function EditorDrawer({
  title,
  term,
  width,
  busy,
  error,
  run,
  onClose,
  onSubmit,
  danger,
  children,
}: EditorDrawerProps) {
  const confirmDanger = async () => {
    if (!danger) return
    const { question, hint, confirm } = danger
    const confirmed = await confirmAction(hint ?? question, confirm, {
      title: hint && question,
    })
    if (confirmed) void run(danger.run)
  }
  return (
    <Drawer
      opened
      busy={busy}
      onClose={onClose}
      position="right"
      size={`min(${width}px, 100%)`}
      title={
        <>
          <Text fw={700}>{title}</Text>
          <Text c="muted" size="xs">
            {term.replace('-', ' ')}
          </Text>
        </>
      }
      // Cancel stands at the foot; a second × here would lie under the
      // window's own on Windows.
      withCloseButton={false}
    >
      {/* What is missing shows in its field, not in the webview's bubble. */}
      <Box component="form" noValidate h="100%" onSubmit={onSubmit} aria-busy={busy}>
        <Stack h="100%" gap="space6">
          {/* The fields scroll above the actions, the scrollbar along the
              drawer's edge. `pos` keeps their hidden inputs scrolling with
              them, not with the drawer. */}
          <Box
            flex={1}
            mih={0}
            mx="-space8"
            px="space8"
            pos="relative"
            style={{ overflow: 'auto' }}
          >
            <Stack>{children}</Stack>
          </Box>
          <FormActions
            error={error}
            busy={busy}
            onCancel={onClose}
            start={
              danger && (
                <Button
                  variant="light"
                  color="danger"
                  disabled={busy}
                  onClick={confirmDanger}
                >
                  {danger.label}
                </Button>
              )
            }
          />
        </Stack>
      </Box>
    </Drawer>
  )
}

interface DayChipsProps {
  value: number[]
  /** The field's path in its form, for the first chip to take its focus. */
  'data-path'?: string
  /** A fieldset's own `disabled` stops a chip but does not pale it. */
  disabled?: boolean
  onChange: (days: number[]) => void
}

/** The weekdays of a meeting or an event. */
export function DayChips({
  value,
  disabled,
  onChange,
  'data-path': path,
}: DayChipsProps) {
  return (
    <Chip.Group
      multiple
      value={value.map(String)}
      onChange={(days) => onChange(days.map(Number).sort((a, b) => a - b))}
    >
      <Group gap="space2" role="group" aria-label={t('courses.weekdays')}>
        {dayNames.map((name, index) => (
          <Chip
            key={name}
            value={String(index + 1)}
            disabled={disabled}
            data-path={index === 0 ? path : undefined}
          >
            {t(dayShort[index])}
          </Chip>
        ))}
      </Group>
    </Chip.Group>
  )
}
