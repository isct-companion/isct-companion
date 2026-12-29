import { useWindowEvent } from '@mantine/hooks'
import { nativeOs } from '@app/api/desktop-bridge'
import type { usePageNavigate } from '@app/features/navigation'
import type { Page } from '@app/lib/route-contract'
import { shortcutPage } from '@app/platform/shortcuts'
import { railPages } from './AppRail'

/** The primary modifier with a digit or a comma opens a page. */
export function usePageShortcuts(
  navigate: ReturnType<typeof usePageNavigate>,
  pagePath: (page: Page) => string
) {
  useWindowEvent('keydown', (event) => {
    const page = shortcutPage(event, nativeOs(), railPages())
    if (!page) return
    event.preventDefault()
    void navigate(pagePath(page))
  })
}
