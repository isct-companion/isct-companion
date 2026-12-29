import { useState } from 'react'
import { ChevronLeft, ChevronRight, Search, X } from 'lucide-react'
import {
  ActionIcon,
  Button,
  Checkbox,
  Chip,
  CloseButton,
  Group,
  Input,
  Pill,
  Text,
  TextInput,
  Tooltip,
} from '@mantine/core'
import { IconButton, RemovablePill } from '@app/components/ui'
import type { ExamLimits, ExamSubject } from '@app/generated/persistence'
import { lookup, t } from '@app/i18n'
import { Row, Rows } from './ExamList'
import { limitOf } from './exam-choices'
import styles from './exams-page.module.scss'
import type { UploadForm } from './use-upload-form'

interface UploadFilesProps {
  upload: UploadForm
  disabled: boolean
  /** Nothing is being sent or left unfinished, so the files may be judged. */
  idle: boolean
}

/** The files to send. Pages go into the PDF in this order. */
export function UploadFiles({ upload, disabled, idle }: UploadFilesProps) {
  const { form, files, fileList, readiness, choosing } = upload
  const several = files.length > 1
  // An empty selection is where the dialog starts, not a mistake; the
  // disabled send button says enough.
  const reason = idle && files.length > 0 && readiness?.reasonKey
  return (
    <Input.Wrapper
      label={t('examShare.uploadFiles')}
      description={t('examShare.upload.fileSelection')}
      error={form.errors.files || (reason && lookup(reason))}
      errorProps={{ role: 'status' }}
    >
      <Group component="ol" gap="space3" aria-label={t('examShare.upload.fileOrder')}>
        {files.map((file, index) => (
          <Group
            component="li"
            gap="space2"
            wrap="nowrap"
            key={file.path}
            className={styles.uploadFile}
          >
            {several && (
              <Text component="span" inherit fw={600} c="muted">
                {index + 1}
              </Text>
            )}
            <Text component="span" inherit truncate title={file.name}>
              {file.name}
            </Text>
            {several && (
              <>
                {/* The files run left to right, so earlier/later. */}
                <IconButton
                  size="xs"
                  label={t('examShare.upload.moveEarlier')}
                  disabled={disabled || index === 0}
                  aria-label={`${t('examShare.upload.moveEarlier')} ${file.name}`}
                  onClick={() => fileList.reorder({ from: index, to: index - 1 })}
                >
                  <ChevronLeft size={12} aria-hidden />
                </IconButton>
                <IconButton
                  size="xs"
                  label={t('examShare.upload.moveLater')}
                  disabled={disabled || index + 1 === files.length}
                  aria-label={`${t('examShare.upload.moveLater')} ${file.name}`}
                  onClick={() => fileList.reorder({ from: index, to: index + 1 })}
                >
                  <ChevronRight size={12} aria-hidden />
                </IconButton>
              </>
            )}
            <Tooltip label={t('common.remove')}>
              <CloseButton
                size="xs"
                disabled={disabled}
                aria-label={`${t('common.remove')} ${file.name}`}
                onClick={() => fileList.remove(index)}
              />
            </Tooltip>
          </Group>
        ))}
        <li>
          <Button
            variant="light"
            size="compact-sm"
            loading={choosing}
            disabled={disabled}
            onClick={() => void upload.chooseFiles()}
          >
            {t('examShare.upload.chooseFiles')}
          </Button>
        </li>
      </Group>
    </Input.Wrapper>
  )
}

interface UploadFieldsProps {
  upload: UploadForm
  limits: ExamLimits
  disabled: boolean
}

/** The subjects the files are for, and a search that adds one. */
export function UploadSubjects({ upload, limits, disabled }: UploadFieldsProps) {
  const { subjects } = upload.form.values
  const [query, setQuery] = useState('')
  const [matches, setMatches] = useState<ExamSubject[]>()

  const search = async () => {
    if (disabled || !query.trim()) return
    const found = await upload.findSubjects(query)
    if (found) setMatches(found)
  }
  const add = async (code: string) => {
    if (!(await upload.edit({ kind: 'addSubject', code }))) return
    setMatches(undefined)
    setQuery('')
  }

  return (
    <Input.Wrapper label={t('examShare.upload.subjects')}>
      <Group gap="space3">
        {subjects.map(({ subject: { code, name }, removable }) =>
          removable ? (
            <RemovablePill
              key={code}
              title={code}
              disabled={disabled}
              removeLabel={`${t('common.remove')} ${name}`}
              onRemove={() => void upload.edit({ kind: 'removeSubject', code })}
            >
              {name} <small>{code}</small>
            </RemovablePill>
          ) : (
            <Pill key={code} title={code}>
              {name} <small>{code}</small>
            </Pill>
          )
        )}
      </Group>
      {(limits.subjects === null || subjects.length < limits.subjects) && (
        <TextInput
          type="search"
          mt="space3"
          maxLength={limitOf(limits.searchQuery)}
          value={query}
          disabled={disabled}
          aria-label={t('examShare.upload.addSubject')}
          placeholder={t('examShare.upload.addSubject')}
          onChange={(event) => {
            setQuery(event.currentTarget.value)
            setMatches(undefined)
          }}
          onKeyDown={(event) => {
            if (event.key !== 'Enter') return
            event.preventDefault()
            void search()
          }}
          rightSection={
            <ActionIcon
              size="sm"
              color="accent"
              disabled={disabled || !query.trim()}
              aria-label={t('examShare.search')}
              onClick={() => void search()}
            >
              <Search size={14} aria-hidden />
            </ActionIcon>
          }
        />
      )}
      {matches && matches.length > 0 && (
        <Rows>
          {matches.map(({ code, name }) => (
            <Row
              key={code}
              title={name}
              meta={code}
              disabled={disabled}
              onClick={() => void add(code)}
            />
          ))}
        </Rows>
      )}
      {matches?.length === 0 && (
        <Text size="sm" c="muted" mt="space3">
          {t('examShare.noSubjects')}
        </Text>
      )}
    </Input.Wrapper>
  )
}

/** Whose exam it is: every teacher's, some of the listed ones, or teachers the
 * list does not have yet. */
export function UploadTeachers({ upload, limits, disabled }: UploadFieldsProps) {
  const { form, update } = upload
  const { draft, teachers } = form.values
  const { allTeachers, teacherIds, newTeachers } = draft
  const namesDisabled = disabled || allTeachers
  const full = limits.newTeachers !== null && newTeachers.length >= limits.newTeachers

  const setAll = (all: boolean) =>
    update(
      all
        ? { allTeachers: true, teacherIds: [], newTeachers: [] }
        : { allTeachers: false }
    )
  const pick = (ids: string[]) => {
    if (limits.teachers === null || ids.length <= limits.teachers)
      update({ teacherIds: ids })
  }

  return (
    <Input.Wrapper label={t('examShare.teacher')}>
      <Checkbox
        label={t('examShare.allTeachers')}
        checked={allTeachers}
        disabled={disabled}
        onChange={(event) => setAll(event.currentTarget.checked)}
      />
      {teachers.length > 0 && (
        <Chip.Group multiple value={teacherIds} onChange={pick}>
          <Group gap="space3" mt="space3">
            {teachers.map((teacher) => (
              <Chip key={teacher.id} value={teacher.id} disabled={namesDisabled}>
                {teacher.name}
              </Chip>
            ))}
          </Group>
        </Chip.Group>
      )}
      {newTeachers.map((_, index) => (
        <Group key={index} mt="space3" wrap="nowrap">
          {(['familyName', 'givenName'] as const).map((part) => (
            <TextInput
              key={part}
              flex={1}
              aria-label={t(`examShare.upload.${part}`)}
              placeholder={t(`examShare.upload.${part}`)}
              maxLength={limitOf(limits.metadataText)}
              disabled={namesDisabled}
              {...form.getInputProps(`draft.newTeachers.${index}.${part}`)}
            />
          ))}
          <IconButton
            label={t('common.remove')}
            disabled={namesDisabled}
            onClick={() => form.removeListItem('draft.newTeachers', index)}
          >
            <X size={16} aria-hidden />
          </IconButton>
        </Group>
      ))}
      <Button
        variant="subtle"
        size="compact-sm"
        mt="space2"
        disabled={namesDisabled || full}
        onClick={() =>
          form.insertListItem('draft.newTeachers', { familyName: '', givenName: '' })
        }
      >
        {t('examShare.upload.newTeacher')}
      </Button>
    </Input.Wrapper>
  )
}
