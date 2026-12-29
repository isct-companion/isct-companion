import { useRef } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Button, Group, Text } from '@mantine/core'
import { deviceClient } from '@app/api/device-client'
import type { CreatedWorkspace, HandInLimits } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { useFileDrop } from '@app/hooks/use-file-drop'
import { fileSize } from './file-row'
import { LmsIcon } from './LmsIcon'
import {
  dropHandInFiles,
  pickHandInFiles,
  readHandInLimits,
} from './assignment-workspace'
import styles from './lms.module.scss'

const formatLimits = ({ maxFiles, maxFileBytes, fileTypes }: HandInLimits) => {
  const parts: string[] = []
  if (maxFiles > 0) parts.push(t('handIn.limitMaxFiles', { count: maxFiles }))
  if (maxFileBytes > 0)
    parts.push(t('handIn.limitMaxSize', { size: fileSize(maxFileBytes) }))
  // A line may break between limits, not inside "250 MB".
  const whole = parts.map((part) => part.replaceAll(' ', '\u00a0'))
  const types = fileTypes.filter((entry) => entry && entry !== '*')
  if (types.length > 0) whole.push(types.join(', '))
  return whole.join('\u00a0· ')
}

interface HandInDropProps {
  assignmentId: string
  busy: boolean
  add: (files: () => Promise<CreatedWorkspace | null>) => void
}

/** Takes files, dropped or chosen, into the assignment's `submit/`. */
export function HandInDrop({ assignmentId, busy, add }: HandInDropProps) {
  const area = useRef<HTMLDivElement>(null)
  // Shown for reference only, so asked for when the person comes near: a
  // failed read is asked again on the next visit.
  const limits = useQuery(
    {
      queryKey: ['hand-in-limits', assignmentId],
      queryFn: () => readHandInLimits(assignmentId),
      enabled: false,
    },
    deviceClient
  )
  const requestLimits = () => {
    if (!limits.data && !limits.isFetching) void limits.refetch()
  }
  const over = useFileDrop(area, !busy, requestLimits, (files) =>
    add(() => dropHandInFiles(assignmentId, files))
  )
  const limitLine = limits.data && formatLimits(limits.data)

  return (
    <div
      ref={area}
      className={styles.lmsHandInDrop}
      data-drag={over || undefined}
      onPointerEnter={requestLimits}
      onFocus={requestLimits}
    >
      <Group gap="space4">
        <LmsIcon name="upload" />
        <div className={styles.lmsHandInText}>
          <Text size="sm" lh={1.35}>
            {t('handIn.dropFiles')}
          </Text>
          {limitLine && (
            <Text size="xs" lh={1.35} c="muted">
              {limitLine}
            </Text>
          )}
        </div>
        <Button
          variant="default"
          disabled={busy}
          onClick={() => add(() => pickHandInFiles(assignmentId))}
        >
          {t('handIn.chooseFiles')}
        </Button>
      </Group>
    </div>
  )
}
