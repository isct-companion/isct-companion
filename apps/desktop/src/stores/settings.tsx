import { createContext, use, useMemo, type ReactNode } from 'react'
import type { Workspace } from '@app/lib/model'
import { attempt } from './notifications'
import { workspaceActions } from './workspace'

export type Settings = Workspace['settings']

// The settings live in the query cache with every other record. A context,
// not a store: a copy would be a second owner to keep in step, and the shell
// renders no page before they are read, so a page never handles their absence.
const SettingsContext = createContext<Settings | null>(null)

interface SettingsProviderProps {
  settings: Settings
  children: ReactNode
}

export function SettingsProvider({ settings, children }: SettingsProviderProps) {
  return <SettingsContext value={settings}>{children}</SettingsContext>
}

/** The person's settings as Core stores them now. */
export function useSettings(): Settings {
  const settings = use(SettingsContext)
  if (!settings) throw new Error('useSettings outside SettingsProvider')
  return settings
}

/** Saves a change to the settings shown now, which Core takes as the baseline:
 * `edit` changes a draft of them, `set` one field. A failure is shown. */
export function useEditSettings() {
  const shown = useSettings()
  return useMemo(() => {
    const edit = (change: (draft: Settings) => void) =>
      attempt(workspaceActions.editSettings(shown, change))
    const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
      edit((draft) => {
        draft[key] = value
      })
    return { edit, set }
  }, [shown])
}
