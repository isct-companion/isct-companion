import { createElement, useEffect } from 'react'
import { attempt, notify } from '@app/stores/notifications'
import { desktopBridge, type AppUpdateStatus } from '@app/api/desktop-bridge'
import type { NoticeDialog } from '@app/components/confirm'
import { workspaceActions, workspaceStore } from '@app/stores/workspace'
import { t } from '@app/i18n'
import { useAppUpdate } from '@app/stores/app-update'
import { lastInstallText } from '@app/lib/app-update-text'
import { UpdateMessage } from '@app/components/ReleaseNotes'

let installReported = false

const install = async (status: AppUpdateStatus, version: string) => {
  if (!status.signedUpdates) {
    await desktopBridge.openExternal(status.releaseUrl)
    return
  }
  if (status.phase !== 'ready' && !(await useAppUpdate.getState().download(version)))
    return
  await workspaceStore.flush()
  await desktopBridge.installAppUpdate(version)
}

export function useDesktopUpdates(
  ready: boolean,
  automatic = false
): NoticeDialog | undefined {
  const status = useAppUpdate((state) => state.status)
  useEffect(() => {
    if (!ready) return
    return desktopBridge.onAppUpdateStatus((status) => useAppUpdate.setState({ status }))
  }, [ready])

  useEffect(() => {
    if (status?.lastInstall?.outcome !== 'installed' || installReported) return
    installReported = true
    notify.info(lastInstallText(status.lastInstall))
  }, [status?.lastInstall])

  const version = status?.version
  if (!ready || !status?.prompt || !version) return
  const downloaded = status.phase === 'ready'
  if (!downloaded && (status.phase !== 'available' || automatic)) return
  return {
    id: `update:${version}`,
    title: t('appUpdate.prompt.title'),
    message: createElement(UpdateMessage, {
      message: t(downloaded ? 'appUpdate.prompt.ready' : 'appUpdate.prompt.available', {
        version,
      }),
      notes: status.notes,
    }),
    choices: [
      { id: 'off', label: t('appUpdate.prompt.turnOff') },
      { id: 'skip', label: t('appUpdate.prompt.skip') },
      {
        id: 'update',
        label: t(
          downloaded ? 'settings.about.installAndQuit' : 'appUpdate.prompt.update'
        ),
      },
    ],
    onChoice: (choice) => {
      switch (choice) {
        case 'update':
          return attempt(install(status, version))
        case 'skip':
          return attempt(workspaceActions.setSettings({ skippedAppVersion: version }))
        case 'off':
          return attempt(workspaceActions.setSettings({ appUpdateChecks: false }))
        default:
          return attempt(desktopBridge.setAppUpdateAside(version))
      }
    },
  }
}
