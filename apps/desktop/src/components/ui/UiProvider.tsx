import { MantineProvider, Tooltip } from '@mantine/core'
import { LucideProvider } from 'lucide-react'
import type { ReactNode } from 'react'
import { cssVariablesResolver, theme } from './theme'

/** The colour scheme is a setting Core keeps (app/use-appearance.ts hands it
 * on), so Mantine's manager stores none; until it is read, the system's. */
const coreKeepsScheme = {
  get: () => 'auto' as const,
  set() {},
  subscribe() {},
  unsubscribe() {},
  clear() {},
}

interface UiProviderProps {
  children: ReactNode
}

/** The theme every control reads, the one line width of the app's icons, and
 * its one tooltip timing: moving between controls skips the delay. */
export function UiProvider({ children }: UiProviderProps) {
  return (
    <MantineProvider
      theme={theme}
      cssVariablesResolver={cssVariablesResolver}
      colorSchemeManager={coreKeepsScheme}
      withGlobalClasses={false}
    >
      <LucideProvider strokeWidth={1.75}>
        <Tooltip.Group openDelay={500} closeDelay={100}>
          {children}
        </Tooltip.Group>
      </LucideProvider>
    </MantineProvider>
  )
}
