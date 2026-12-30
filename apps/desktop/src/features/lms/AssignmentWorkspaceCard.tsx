import { useState, type ReactNode } from 'react'
import {
  Box,
  Button,
  Card,
  Group,
  SegmentedControl,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { confirmAction } from '@app/components/confirm'
import { IconButton } from '@app/components/ui'
import type {
  AssignmentState,
  AssignmentWorkspace,
  HandInAvailability,
} from '@app/generated/persistence'
import { t } from '@app/i18n'
import { createWorkspace } from './assignment-workspace'
import { HandInDrop } from './HandInDrop'
import { HandInIssueList } from './HandInIssueList'
import { FileTile, LmsIcon } from './LmsIcon'
import { useHandIn, type HandIn } from './use-hand-in'

interface ZipNameProps {
  saved: string
  save: (name: string) => void
}

/** The ZIP's name, saved when the field is left. */
function ZipName({ saved, save }: ZipNameProps) {
  const [name, setName] = useState(saved)
  return (
    <TextInput
      w={200}
      aria-label={t('lms.zipFileName')}
      value={name}
      spellCheck={false}
      onChange={(event) => setName(event.target.value)}
      onBlur={() => name !== saved && save(name)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur()
      }}
    />
  )
}

interface WorkspaceCardProps {
  workspace: AssignmentWorkspace
  handIn: HandIn
  /** Takes files into this folder; absent when it takes none. */
  drop?: ReactNode
}

/** The assignment's folder: what is in it, adding to it, where to open it, and
 * how it is handed in. */
function WorkspaceCard({ workspace, handIn, drop }: WorkspaceCardProps) {
  const { name, path, submitFiles, zip, zipName } = workspace
  const { issues, limits } = handIn
  const remove = async () => {
    const confirmed = await confirmAction(
      t('lms.deleteTheWorkspaceNameAnd', { name }),
      t('common.delete')
    )
    if (confirmed) handIn.remove(path)
  }
  return (
    <Card
      component="section"
      maw={520}
      mt="space5"
      p="space6"
      aria-label={t('lms.workspace')}
    >
      <Stack gap="space5">
        <Group component="header" gap="space5" wrap="nowrap">
          <FileTile family="folder" />
          <Box flex={1} miw={0}>
            <Text size="md" fw={600} truncate title={name}>
              {name}
            </Text>
            <Text size="xs" c="muted">
              {submitFiles.length
                ? t('lms.submitCountFiles', { count: submitFiles.length })
                : t('lms.submitIsEmpty')}
            </Text>
          </Box>
          <IconButton
            color="danger"
            label={t('lms.deleteWorkspace')}
            disabled={handIn.busy}
            onClick={() => void remove()}
          >
            <LmsIcon name="trash" />
          </IconButton>
        </Group>
        {drop}
        {issues && limits && <HandInIssueList issues={issues} limits={limits} />}
        <Group gap="space4">
          <Button
            variant="default"
            onClick={() => handIn.openIn('vscode')}
            leftSection={<LmsIcon name="code" size={14} />}
          >
            {t('lms.openInVSCode')}
          </Button>
          <Button
            variant="default"
            onClick={() => handIn.openIn('finder')}
            leftSection={<LmsIcon name="folder" size={14} />}
          >
            {t('lms.openFolder')}
          </Button>
        </Group>
        <Group gap="space4">
          <SegmentedControl
            aria-label={t('lms.handInAs')}
            size="xs"
            value={zip ? 'zip' : 'files'}
            onChange={(next) => handIn.handInAs(next === 'zip', zipName)}
            data={[
              { value: 'files', label: t('lms.files') },
              { value: 'zip', label: t('lms.zip') },
            ]}
          />
          {zip && (
            <ZipName
              key={zipName}
              saved={zipName}
              save={(next) => handIn.handInAs(true, next)}
            />
          )}
        </Group>
      </Stack>
    </Card>
  )
}

interface AssignmentWorkspaceFooterProps {
  assignment: { id: string }
  state: AssignmentState | undefined
  availability?: HandInAvailability
  dueAt?: string
  /** The button that marks the work done, or takes that back. */
  mark?: ReactNode
  /** Opens the assignment in the LMS; undefined when it has no LMS page. */
  submit?: (preparedUrl?: string) => void
}

/**
 * Desktop assignment footer: the assignment workspace and a handoff to the official draft upload area.
 */
export function AssignmentWorkspaceFooter({
  assignment,
  state,
  availability,
  dueAt,
  mark,
  submit,
}: AssignmentWorkspaceFooterProps) {
  const handIn = useHandIn(assignment.id, { state, availability, dueAt })
  const { view, workspace, lost, missing, busy, error } = handIn
  const draft = view?.handIn === 'prepareDraft'
  const drop = submit && availability === 'prepareDraft' && (
    <HandInDrop assignmentId={assignment.id} busy={busy} add={handIn.create} />
  )
  return (
    <>
      {workspace ? (
        <WorkspaceCard workspace={workspace} handIn={handIn} drop={drop} />
      ) : (
        drop && (
          <Box maw={520} mt="space5">
            {drop}
          </Box>
        )
      )}
      {draft && (
        <Text size="sm" c="muted" mt="space4">
          {t('lms.filesUploadToTheLMS')}
        </Text>
      )}
      {lost && (
        <Text size="sm" c="muted" mt="space4" role="status">
          {t('lms.theWorkspaceFolderNameIs', { name: lost })}
        </Text>
      )}
      <Group component="footer" gap="space2" mt="space4">
        {submit && draft && (
          <Button
            rightSection={<LmsIcon name="external" size={14} />}
            disabled={busy}
            onClick={() => handIn.prepare(submit)}
          >
            {t('lms.prepareInLMS')}
          </Button>
        )}
        {submit && (
          <Button
            variant="subtle"
            rightSection={<LmsIcon name="external" size={14} />}
            onClick={() => submit()}
          >
            {t('lms.viewInLMS')}
          </Button>
        )}
        {view && !workspace && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() => handIn.create(() => createWorkspace(assignment.id))}
          >
            {t(busy ? 'lms.creatingWorkspace' : 'lms.createWorkspace')}
          </Button>
        )}
        {mark}
      </Group>
      {missing.length > 0 && (
        <Text size="sm" c="danger" mt="space3" role="status">
          {t('lms.attachmentsNotDownloaded', { names: missing.join(', ') })}
        </Text>
      )}
      {error && (
        <Text size="sm" c="danger" mt="space3" role="alert">
          {error}
        </Text>
      )}
    </>
  )
}
