import {
  Group,
  Input,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { FormActions, Modal } from '@app/components/ui'
import type {
  ExamAnswerSource,
  ExamChoices,
  ExamProvenance,
  ExamRole,
  ExamUploadDraft,
  ExamUploadFile,
  ExamUploadForm,
  ExamUploadStatus,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { UploadFiles, UploadSubjects, UploadTeachers } from './UploadFields'
import { UploadProgress, UploadRecovery } from './UploadStatus'
import { limitOf, occasionOptions, roleOptions, yearOptions } from './exam-choices'
import { useUploadForm } from './use-upload-form'

const sourceOptions = (values: (ExamProvenance | ExamAnswerSource)[]) =>
  values.map((value) => ({ value, label: t(`examShare.upload.${value}`) }))

interface UploadDialogProps {
  form: ExamUploadForm
  choices: ExamChoices
  /** An upload is under way. */
  running: boolean
  status: ExamUploadStatus
  send: (files: ExamUploadFile[], draft: ExamUploadDraft) => void
  recover: () => void
  close: () => void
}

/** Shares a past exam. Core owns the form: it starts it from a subject or a
 * request, applies the edits that follow a rule (subjects, role), checks the
 * files and merges photos into one PDF; this dialog keeps the choices. */
export function UploadDialog({
  form: initial,
  choices,
  running,
  status,
  send,
  recover,
  close,
}: UploadDialogProps) {
  const upload = useUploadForm(initial)
  const { form, files, readiness, update, edit } = upload
  const { draft, subjects, request } = form.values
  const { limits } = choices
  const role = choices.roles.find((choice) => choice.role === draft.role)
  const occasions = role?.occasions ?? []
  const answerSources = role?.answerSources ?? []
  const numbered = draft.occasion !== null && choices.numbered.includes(draft.occasion)
  const pending = status.phase === 'pending'
  const waiting = running || upload.choosing || upload.asking
  const disabled = waiting || pending
  const canSend = !disabled && readiness?.reasonKey === null

  return (
    <Modal
      opened
      busy={waiting}
      onClose={close}
      closeOnClickOutside={false}
      withCloseButton={!waiting}
      size="lg"
      title={
        request
          ? t('examShare.upload.answerRequest')
          : t('examShare.uploadTitle', { subject: subjects[0]?.subject.name ?? '' })
      }
    >
      <form
        onSubmit={form.onSubmit((values) => {
          if (canSend) send(files, values.draft)
        })}
      >
        <Stack>
          <UploadFiles upload={upload} disabled={disabled} idle={!pending && !running} />
          <UploadSubjects upload={upload} limits={limits} disabled={disabled} />
          <Select
            label={t('examShare.upload.role')}
            value={draft.role}
            disabled={disabled}
            onChange={(value) => void edit({ kind: 'role', role: value as ExamRole })}
            data={roleOptions(choices.roles.map((choice) => choice.role))}
          />
          {draft.role === 'other' && (
            <TextInput
              label={t('examShare.upload.roleText')}
              maxLength={limitOf(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps('draft.roleText')}
            />
          )}
          <Group grow gap="space6">
            <Select
              label={t('examShare.year')}
              value={draft.academicYear ? String(draft.academicYear) : ''}
              disabled={disabled}
              onChange={(value) => update({ academicYear: Number(value) || null })}
              data={[
                ...yearOptions(choices),
                { value: '', label: t('examShare.unknownYear') },
              ]}
            />
            {/* A role with one occasion has it set by Core. The picker
                starts again when Core clears the occasion, since a select
                with no value keeps its last pick. */}
            {occasions.length > 1 && (
              <Select
                key={draft.occasion === null ? 'unpicked' : 'picked'}
                label={t('examShare.occasion')}
                placeholder={t('examShare.upload.pickOccasion')}
                disabled={disabled}
                {...form.getInputProps('draft.occasion')}
                data={occasionOptions(occasions)}
              />
            )}
            {numbered && limits.occasionNumberMax !== null && (
              <Select
                label={t('examShare.upload.occasionNumber')}
                value={String(draft.occasionNumber)}
                disabled={disabled}
                onChange={(value) => update({ occasionNumber: Number(value) })}
                data={[
                  { value: '0', label: t('examShare.upload.noNumber') },
                  ...Array.from({ length: limits.occasionNumberMax }, (_, i) =>
                    String(i + 1)
                  ),
                ]}
              />
            )}
          </Group>
          {draft.occasion === 'other' && (
            <TextInput
              label={t('examShare.upload.occasionText')}
              maxLength={limitOf(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps('draft.occasionText')}
            />
          )}
          <UploadTeachers upload={upload} limits={limits} disabled={disabled} />
          <Input.Wrapper label={t('examShare.upload.provenance')}>
            <SegmentedControl
              disabled={disabled}
              {...form.getInputProps('draft.provenance')}
              data={sourceOptions(choices.provenances)}
            />
          </Input.Wrapper>
          {answerSources.length > 0 && (
            <Input.Wrapper label={t('examShare.upload.answerSource')}>
              <SegmentedControl
                disabled={disabled}
                {...form.getInputProps('draft.answerSource')}
                value={draft.answerSource ?? ''}
                data={sourceOptions(answerSources)}
              />
            </Input.Wrapper>
          )}
          <SimpleGrid cols={2} spacing="space6">
            <TextInput
              label={t('examShare.upload.variant')}
              maxLength={limitOf(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps('draft.variant')}
            />
            <TextInput
              label={t('examShare.upload.note')}
              maxLength={limitOf(limits.note)}
              disabled={disabled}
              {...form.getInputProps('draft.note')}
            />
          </SimpleGrid>
          <Text size="sm" c="muted">
            {t('examShare.uploadPublic')}
          </Text>
          {running && <UploadProgress status={status} />}
          {pending && !running && <UploadRecovery recover={recover} />}
          <FormActions
            busy={waiting}
            onCancel={close}
            submit={t('examShare.upload.title')}
            submitProps={{ loading: running, disabled: !canSend }}
          />
        </Stack>
      </form>
    </Modal>
  )
}
