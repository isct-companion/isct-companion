import { useEffect, useRef, useState } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import { t } from '@app/i18n'
import { useSettings } from '@app/stores/settings'
import { dataNoticeDialog } from '@app/features/guide/DataNotice'
import { useWelcome, WelcomeSheet } from '@app/features/guide/guide'
import {
  ConfirmDialogs,
  useConfirmationPending,
  type NoticeDialog,
} from '@app/components/confirm'
import { classGroupDialog } from '@app/pages/courses/ClassGroupPicker'
import { attempt, notify, useUndoAvailable } from '@app/stores/notifications'
import { useSurfaceBlocked } from '@app/components/ui/modal-state'
import { useSync } from '@app/stores/sync'
import { workspaceActions } from '@app/stores/workspace'
import { scheduleQuery } from '@app/api/core-query'
import { tokyoToday, nowIso } from '@app/lib/clock'
import type { ClassGroupChoice } from '@app/lib/model'
import { useDesktopUpdates } from './use-desktop-updates'

/** Asks for the red/white group once 教務Web was read again and Core still
 * needs it. */
function useClassGroupOffer(): NoticeDialog | undefined {
  const [group, setGroup] = useState<ClassGroupChoice>()
  const sources = useSync().sources
  const kyomu = sources.find((source) => source.source === 'kyomu')?.lastUpdated ?? null
  const lastKyomu = useRef<string | null | undefined>(undefined)
  useEffect(() => {
    if (!sources.length) return
    const previous = lastKyomu.current
    lastKyomu.current = kyomu
    if (previous === undefined || kyomu === null || kyomu === previous) return
    let cancelled = false
    void scheduleQuery({
      kind: 'classGroups',
      today: tokyoToday(),
    })
      .then((choices) => {
        if (!cancelled) setGroup(choices.find((choice) => choice.needsChoice))
      })
      .catch(() => undefined)
    return () => {
      cancelled = true
    }
  }, [kyomu, sources.length])

  if (!group) return undefined
  const close = () => setGroup(undefined)
  return classGroupDialog(
    group,
    (value) => {
      close()
      attempt(workspaceActions.setClassGroup(group.semester, value))
    },
    close
  )
}

interface WorkspaceDialogsProps {
  connected: boolean
}

export function WorkspaceDialogs({ connected }: WorkspaceDialogsProps) {
  const settings = useSettings()
  const clockWarning = useRef(false)
  useEffect(() => {
    return desktopBridge.onCloudSyncState(({ clockSkew }) => {
      if (clockSkew && !clockWarning.current) notify.info(t('settings.backup.clockSkew'))
      clockWarning.current = clockSkew
    })
  }, [])
  // Answered here but not yet stored: the notice must not queue again while
  // the write is on its way.
  const [dataNoticeAnswered, setDataNoticeAnswered] = useState(false)
  const needsDataNotice = !settings.dataNoticeAcknowledgedAt && !dataNoticeAnswered
  const [dataNoticeAttempt, setDataNoticeAttempt] = useState(0)
  const [needsWelcome, finishWelcome] = useWelcome()
  const [welcomeOpen, setWelcomeOpen] = useState(false)
  const groupOffer = useClassGroupOffer()
  const updateOffer = useDesktopUpdates(true, settings.automaticAppUpdates)
  const blocked = useSurfaceBlocked()
  const undo = useUndoAvailable()
  const confirming = useConfirmationPending()
  useEffect(() => {
    if (needsWelcome && !welcomeOpen && !blocked && !undo && !confirming) {
      setWelcomeOpen(true)
    }
  }, [needsWelcome, welcomeOpen, blocked, undo, confirming])

  const acknowledgeDataNotice = () => {
    setDataNoticeAnswered(true)
    void workspaceActions
      .setSettings({
        dataNoticeAcknowledgedAt: nowIso(),
      })
      .catch((error) => {
        notify.error(error)
        setDataNoticeAnswered(false)
        setDataNoticeAttempt((attempt) => attempt + 1)
      })
  }
  const closeWelcome = () => {
    if (needsDataNotice) acknowledgeDataNotice()
    finishWelcome()
    setWelcomeOpen(false)
  }
  const automaticDialogs = (): NoticeDialog[] => {
    // The welcome sheet carries the data notice; alone, the notice is only for
    // a device that saw the welcome before acknowledging.
    if (needsWelcome || welcomeOpen) return []
    if (needsDataNotice)
      return [dataNoticeDialog(dataNoticeAttempt, acknowledgeDataNotice)]
    const update = settings.appUpdateChecks !== false ? updateOffer : undefined
    return [groupOffer, update].filter((dialog) => dialog !== undefined)
  }

  return (
    <>
      {welcomeOpen && (
        <WelcomeSheet
          connected={connected}
          noticeNeeded={needsDataNotice}
          close={closeWelcome}
        />
      )}
      <ConfirmDialogs automatic={automaticDialogs()} />
    </>
  )
}
