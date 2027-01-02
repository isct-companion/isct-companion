import {
  ColorInput,
  Group,
  Input,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  TextInput,
} from '@mantine/core'
import { isNotEmpty, useForm } from '@mantine/form'
import { useState } from 'react'
import { scheduleQuery, useScheduleQuery } from '@app/api/core-query'
import { FormActions, Modal } from '@app/components/ui'
import {
  COURSE_PALETTE,
  type EventFields,
  type EventProblem,
  type NewEventDraft,
} from '@app/generated/persistence'
import {
  focusField,
  focusFirstError,
  useFormGuard,
} from '@app/hooks/use-submission-guard'
import { t, type MessageKey } from '@app/i18n'
import { tokyoToday } from '@app/lib/clock'
import type { PersonalEvent, TermId } from '@app/lib/model'
import { courseActions } from '@app/stores/course-actions'
import { courseEditors, type EventSlot } from '@app/stores/course-editors'
import { eventActions } from '@app/stores/event-actions'
import { notify } from '@app/stores/notifications'
import { DayChips, EditorDrawer } from './EditorDrawer'

interface NewEventEditorProps {
  term: TermId
  /** The timetable cell the event was asked for. */
  slot?: EventSlot
}

/** A new event starts as Core lays it out: the cell's day and periods when a
 * timetable cell asked for it, else today's weekday at 5–6限. Without Core's
 * answer the editor still opens, with nothing chosen. */
export function NewEventEditor({ term, slot }: NewEventEditorProps) {
  const draft = useScheduleQuery({
    kind: 'newEventDraft',
    date: tokyoToday(),
    weekday: slot?.day ?? null,
    periods: slot?.periods ?? null,
  })
  // Once open the form stays: a failed save has every answer read again, and
  // what was typed must outlast that.
  const [opened, setOpened] = useState(false)
  if (!opened && draft.pending && !draft.error) return null
  if (!opened) setOpened(true)
  return <EventEditor defaults={draft.value} term={term} />
}

/** What the form says for each problem Core finds with an event, and where:
 * the order is a rule over two fields. */
const EVENT_PROBLEMS: Record<
  EventProblem,
  { message: MessageKey; field: keyof EventFields | 'root' }
> = {
  title: { message: 'courses.eventNeedsATitle', field: 'title' },
  days: { message: 'courses.pickAtLeastOneWeekday', field: 'days' },
  order: { message: 'courses.theEventMustEndAfter', field: 'root' },
  color: { message: 'courses.eventColorIsInvalid', field: 'color' },
}

interface EventEditorProps {
  event?: PersonalEvent
  /** A new event's day and times. */
  defaults?: Pick<NewEventDraft, 'days' | 'startTime' | 'endTime'>
  term: TermId
}

export function EventEditor({ event, defaults, term }: EventEditorProps) {
  const start = event ?? defaults
  const form = useForm<EventFields>({
    initialValues: {
      title: event?.title ?? '',
      room: event?.room ?? '',
      days: start?.days ?? [],
      startTime: start?.startTime ?? '',
      endTime: start?.endTime ?? '',
      color: event?.color,
    },
    // Core refuses each of these empty too.
    validate: {
      title: isNotEmpty(t('courses.eventNeedsATitle')),
      days: isNotEmpty(t('courses.pickAtLeastOneWeekday')),
      startTime: isNotEmpty(t('forms.required')),
      endTime: isNotEmpty(t('forms.required')),
    },
  })
  const run = useFormGuard(form)

  const close = () => courseEditors.editEvent(null)
  const save = async (draft: EventFields) => {
    const trimmed = { ...draft, title: draft.title.trim(), room: draft.room?.trim() }
    await eventActions.save(trimmed, term, event)
    close()
    notify.info(t('app.eventSaved'))
  }
  const submit = form.onSubmit((draft, submission) => {
    const element = submission?.currentTarget
    return run(async () => {
      // Core judges the form as saving would (`EventCheck`); saving checks
      // again, so a form Core has not answered for still saves.
      const { title, days, startTime, endTime, color } = draft
      const check = await scheduleQuery({
        kind: 'eventCheck',
        title,
        days,
        startTime,
        endTime,
        color,
      })
      if (!check?.problem) return save(draft)
      const { message, field } = EVENT_PROBLEMS[check.problem]
      form.setFieldError(field, t(message))
      focusField(element, field)
    })
  }, focusFirstError)

  return (
    <EditorDrawer
      title={t(event ? 'courses.editWeeklyEvent' : 'courses.newWeeklyEvent')}
      term={term}
      width={440}
      busy={form.submitting}
      error={form.errors.root}
      run={run}
      onClose={close}
      onSubmit={submit}
      danger={
        event && {
          label: t('courses.deleteEvent'),
          hint: t('courses.removeThisEventFromYour'),
          question: t('courses.deleteTitle', { title: event.title }),
          confirm: t('common.delete'),
          run: async () => {
            await eventActions.delete(event)
            close()
            notify.info(t('app.eventDeleted'))
          },
        }
      }
    >
      <TextInput
        data-autofocus
        required
        label={t('courses.title')}
        {...form.getInputProps('title')}
      />
      <TextInput label={t('common.room')} {...form.getInputProps('room')} />
      <Input.Wrapper
        labelElement="div"
        label={t('courses.everyWeekOn')}
        error={form.errors.days}
      >
        <DayChips {...form.getInputProps('days')} value={form.values.days} />
      </Input.Wrapper>
      {/* A new event without a choice gets its colour from Core. */}
      <ColorInput
        label={t('courses.color')}
        aria-label={t('courses.customColor')}
        swatches={[...COURSE_PALETTE]}
        {...form.getInputProps('color')}
        value={form.values.color ?? COURSE_PALETTE[0]}
      />
      <SimpleGrid cols={2} spacing="space6">
        <TextInput
          type="time"
          required
          label={t('courses.starts')}
          {...form.getInputProps('startTime')}
        />
        <TextInput
          type="time"
          required
          label={t('courses.ends')}
          {...form.getInputProps('endTime')}
        />
      </SimpleGrid>
    </EditorDrawer>
  )
}

interface TermDialogProps {
  existing: TermId[]
  defaultYear: number
}

export function TermDialog({ existing, defaultYear }: TermDialogProps) {
  const form = useForm({
    initialValues: { year: String(defaultYear), quarter: '1Q' },
  })
  const term = `${form.values.year}-${form.values.quarter}` as TermId
  const taken = existing.includes(term)
  const years = Array.from({ length: 7 }, (_, i) => String(defaultYear - 3 + i))

  const close = () => courseEditors.addTerm(false)
  const add = async () => {
    if (taken) return
    try {
      await courseActions.addTerm(term)
      close()
    } catch (error) {
      notify.error(error)
    }
  }

  return (
    <Modal opened onClose={close} title={t('courses.addQuarter')} size="sm" centered>
      <form onSubmit={form.onSubmit(() => void add())}>
        <Stack>
          <Group gap="space4" wrap="nowrap">
            <Select
              flex={1}
              aria-label={t('common.academicYear')}
              {...form.getInputProps('year')}
              data={years}
            />
            <SegmentedControl
              data={['1Q', '2Q', '3Q', '4Q']}
              {...form.getInputProps('quarter')}
            />
          </Group>
          <FormActions
            error={taken && t('courses.thisQuarterAlreadyExists')}
            onCancel={close}
            submit={t('courses.addTerm', { term: term.replace('-', ' ') })}
            submitProps={{ disabled: taken }}
          />
        </Stack>
      </form>
    </Modal>
  )
}
