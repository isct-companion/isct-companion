import {
  Input,
  Radio,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Textarea,
} from '@mantine/core'
import { useForm } from '@mantine/form'
import { FormActions, Modal } from '@app/components/ui'
import type {
  ExamChoices,
  ExamOccasion,
  ExamRole,
  ExamSubjectPage,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { notify } from '@app/stores/notifications'
import { limitOf, occasionOptions, roleOptions, yearOptions } from './exam-choices'

interface RequestDialogProps {
  subject: ExamSubjectPage
  choices: ExamChoices
  close: () => void
}

/** Asks for documents of one subject; every field but the subject is optional. */
export function RequestDialog({ subject, choices, close }: RequestDialogProps) {
  // "" and "any" stand for no choice.
  const form = useForm({
    initialValues: {
      classId: '',
      year: '',
      occasion: '',
      role: 'any',
      description: '',
    },
  })
  const classes = subject.rows.flatMap((row) =>
    row.classIds.slice(0, 1).map((id) => ({
      value: String(id),
      label:
        [...row.labels, ...row.teachers.map(({ name }) => name), row.taughtIn]
          .filter(Boolean)
          .join(' · ') || String(id),
    }))
  )

  const send = async (values: typeof form.values) => {
    const created = await pastExamActions.createRequest({
      subjectCode: subject.subject.code,
      classId: Number(values.classId) || null,
      academicYear: Number(values.year) || null,
      occasion: (values.occasion || null) as ExamOccasion | null,
      wantedRole: values.role === 'any' ? null : (values.role as ExamRole),
      description: values.description.trim(),
    })
    if (!created) return
    close()
    notify.info(t('examShare.requestCreated'))
  }

  return (
    <Modal opened onClose={close} title={t('examShare.newRequest')}>
      <form onSubmit={form.onSubmit(send)}>
        <Stack>
          {classes.length > 1 && (
            <Select
              label={t('examShare.class')}
              {...form.getInputProps('classId')}
              data={[{ value: '', label: t('examShare.allClasses') }, ...classes]}
            />
          )}
          <SimpleGrid cols={2} spacing="space6">
            <Select
              label={t('examShare.year')}
              {...form.getInputProps('year')}
              data={[
                { value: '', label: t('examShare.allYears') },
                ...yearOptions(choices),
              ]}
            />
            <Select
              label={t('examShare.occasion')}
              {...form.getInputProps('occasion')}
              data={[
                { value: '', label: t('examShare.allOccasions') },
                ...occasionOptions(choices.requestOccasions),
              ]}
            />
          </SimpleGrid>
          <Input.Wrapper label={t('examShare.fileType')}>
            <SegmentedControl
              {...form.getInputProps('role')}
              data={[
                { value: 'any', label: t('examShare.anyRole') },
                ...roleOptions(choices.requestRoles),
              ]}
            />
          </Input.Wrapper>
          <Textarea
            label={t('examShare.description')}
            rows={3}
            maxLength={limitOf(choices.limits.requestDescription)}
            {...form.getInputProps('description')}
          />
          <FormActions
            onCancel={close}
            submit={t('examShare.sendRequest')}
            submitProps={{ loading: form.submitting }}
          />
        </Stack>
      </form>
    </Modal>
  )
}

interface ReportDialogProps {
  /** The document reported. */
  id: string
  choices: ExamChoices
  close: () => void
}

export function ReportDialog({ id, choices, close }: ReportDialogProps) {
  const form = useForm({
    initialValues: { reason: choices.reportReasons.at(0), detail: '' },
  })

  const send = async ({ reason, detail }: typeof form.values) => {
    if (!reason || !(await pastExamActions.report(id, reason, detail.trim()))) return
    close()
    notify.info(t('examShare.reported'))
  }

  return (
    <Modal opened onClose={close} title={t('examShare.report')}>
      <form onSubmit={form.onSubmit(send)}>
        <Stack>
          <Radio.Group
            label={t('examShare.reportReason')}
            {...form.getInputProps('reason')}
            value={form.values.reason ?? ''}
          >
            <Stack gap="space5">
              {choices.reportReasons.map((value) => (
                <Radio key={value} value={value} label={t(`examShare.reason.${value}`)} />
              ))}
            </Stack>
          </Radio.Group>
          <Textarea
            label={t('examShare.description')}
            rows={3}
            maxLength={limitOf(choices.limits.reportDetail)}
            {...form.getInputProps('detail')}
          />
          <FormActions
            onCancel={close}
            submit={t('examShare.sendReport')}
            submitProps={{ color: 'danger', loading: form.submitting }}
          />
        </Stack>
      </form>
    </Modal>
  )
}
