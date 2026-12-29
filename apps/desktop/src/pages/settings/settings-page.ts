import { createContext, use } from 'react'
import type { resolveCapabilities } from '@app/api/capabilities'
import type { Section } from '@app/lib/route-contract'

interface SettingsPage {
  /** What this build and this device can do. */
  caps: ReturnType<typeof resolveCapabilities>
  /** Shows another section in place of this one. */
  openSection: (section: Section) => void
}

export const SettingsPageContext = createContext<SettingsPage | null>(null)

/** What every section of Settings may need from the page around it. */
export function useSettingsPage(): SettingsPage {
  const page = use(SettingsPageContext)
  if (!page) throw new Error('useSettingsPage outside Settings')
  return page
}
