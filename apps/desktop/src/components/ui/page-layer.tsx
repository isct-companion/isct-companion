import {
  MantineThemeProvider,
  mergeThemeOverrides,
  type MantineTheme,
  type MantineThemeOverride,
} from '@mantine/core'
import { createContext, use, useMemo, type ReactNode } from 'react'
import { theme } from './theme'

const PageLayer = createContext<HTMLElement | null>(null)
const TopPageLayer = createContext<HTMLElement | null>(null)

/** The layer the enclosing page's overlays mount in, if there is one. */
export const usePageLayer = () => use(PageLayer)

interface PageLayerProviderProps {
  layer: HTMLElement
  children: ReactNode
}

/**
 * Mounts every overlay of the page under it in `layer`. The theme carries the
 * place, so each Mantine portal on the page finds it by itself.
 */
export function PageLayerProvider({ layer, children }: PageLayerProviderProps) {
  const top = use(TopPageLayer) ?? layer
  const placed = useMemo(() => {
    // A dialog covers the whole window, so it never mounts in a pane's nested
    // layer, whose ancestors may confine and clip it.
    const dialog = (name: 'Modal' | 'Drawer') => ({
      // Theirs are a function, which a merge replaces instead of adding to.
      defaultProps: (current: MantineTheme) => ({
        ...theme.components?.[name]?.defaultProps(current),
        portalProps: { target: top },
      }),
    })
    const place: MantineThemeOverride = {
      components: {
        Portal: { defaultProps: { target: layer } },
        Modal: dialog('Modal'),
        Drawer: dialog('Drawer'),
      },
    }
    return mergeThemeOverrides(theme, place)
  }, [layer, top])
  return (
    <PageLayer value={layer}>
      <TopPageLayer value={top}>
        <MantineThemeProvider inherit={false} theme={placed}>
          {children}
        </MantineThemeProvider>
      </TopPageLayer>
    </PageLayer>
  )
}
