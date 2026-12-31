import { useState } from 'react'
import { Anchor, SegmentedControl, Stack, Text, TextInput } from '@mantine/core'
import { useForm } from '@mantine/form'
import { ConflictChoice } from '@app/components/ConflictChoice'
import { ErrorBanner, FormActions, Modal, Skeleton } from '@app/components/ui'
import type { Block } from '@app/features/timetable/block'
import { dayShort } from '@app/features/timetable/timetable'
import { useFormGuard } from '@app/hooks/use-submission-guard'
import type { ClassRoom, RoomScope, RoomSlot } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { periodsLabel } from '@app/lib/periods'
import { useScheduleQuery } from '@app/api/core-query'
import { sessionActions } from '@app/stores/session-actions'

/** `每周五 第 7–8 节`, or its own times for a class without periods. */
const slotLabel = (slot: RoomSlot) =>
  t('timetable.everyWeekAt', {
    day: t(dayShort[slot.day - 1]),
    time: periodsLabel(slot.periods) ?? `${slot.startTime}–${slot.endTime}`,
  })

const scopeLabel = (scope: RoomScope, slot: RoomSlot | null) => {
  if (scope === 'course') return t('timetable.everyClass')
  return scope === 'slot' && slot ? slotLabel(slot) : t('timetable.thisLessonOnly')
}

interface ClassRoomEditorProps {
  block: Block
  close: () => void
}

/** The room of one class, for the classes Core's `ClassRoom` offers. An empty
 * room follows the school, or the weekly room. */
export function ClassRoomEditor({ block, close }: ClassRoomEditorProps) {
  const live = useScheduleQuery({ kind: 'classRoom', key: block.key })
  // The answer as the form opened: `seen` is the room the person saw, also
  // when the school changes it while they type.
  const [answer, setAnswer] = useState<ClassRoom>()
  if (!answer && live.value && !live.pending && !live.error) setAnswer(live.value)
  // What the person changed; the rest stays as the form opened.
  const form = useForm<{ room?: string; scope?: RoomScope }>({
    initialValues: { room: undefined, scope: undefined },
  })
  const run = useFormGuard(form)
  const busy = form.submitting
  const room = form.values.room ?? answer?.room ?? ''
  const scope = form.values.scope ?? answer?.scope ?? 'once'
  const save = (room: string, scope: RoomScope) =>
    run(async () => {
      await sessionActions.setRoom(block.key, room, scope, answer?.seen)
      close()
    })
  const school = answer?.schoolRoom
  const scopes = (answer?.scopes ?? []).map((value) => ({
    value,
    label: scopeLabel(value, answer?.slot ?? null),
  }))
  return (
    <Modal
      opened
      busy={busy}
      onClose={close}
      title={`${t('timetable.changeRoom')} · ${block.title}`}
      size="sm"
    >
      {!answer && !live.error && <Skeleton count={1} />}
      {!answer && live.error && (
        <ErrorBanner onRetry={live.retry}>{live.error}</ErrorBanner>
      )}
      {answer?.conflict && (
        <Stack aria-busy={busy}>
          <ConflictChoice
            label={t('common.room')}
            mine={answer.conflict.room}
            published={answer.conflict.schoolRoom}
            busy={busy}
            onKeep={() => void save(answer.room, 'slot')}
            onFollow={() => void save('', 'slot')}
          />
          {form.errors.root && (
            <Text size="sm" c="danger" role="alert">
              {form.errors.root}
            </Text>
          )}
        </Stack>
      )}
      {answer && !answer.conflict && (
        <form aria-busy={busy} onSubmit={form.onSubmit(() => save(room, scope))}>
          <Stack>
            <TextInput
              // The dialog looks for its field on opening; one that waited
              // for the answer takes the focus itself.
              data-autofocus
              autoFocus
              label={t('common.room')}
              {...form.getInputProps('room')}
              value={room}
              description={
                school && (
                  // The school's room goes into the field.
                  <Anchor
                    component="button"
                    type="button"
                    onClick={() => form.setFieldValue('room', school)}
                  >
                    {t('exam.sourceValue', { value: school })}
                  </Anchor>
                )
              }
            />
            {scopes.length > 1 && (
              <SegmentedControl
                aria-label={t('timetable.changeRoom')}
                {...form.getInputProps('scope')}
                value={scope}
                data={scopes}
              />
            )}
            <FormActions error={form.errors.root} busy={busy} onCancel={close} />
          </Stack>
        </form>
      )}
    </Modal>
  )
}
