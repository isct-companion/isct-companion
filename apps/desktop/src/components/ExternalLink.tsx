import type { AnchorHTMLAttributes, MouseEvent } from 'react'
import { openExternalUrl } from '@app/platform/external-url'

/** The one cue that a control leaves the app for the system browser. In-app
 * navigation uses "›" instead. */
export const ExternalCue = () => <span aria-hidden>{' ↗'}</span>

interface ExternalLinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {
  href: string
}

/** An `<a>` that opens its `href` in the system browser. */
export function ExternalLink({ href, onClick, ...props }: ExternalLinkProps) {
  return (
    <a
      {...props}
      href={href}
      rel="noreferrer"
      onClick={(event: MouseEvent<HTMLAnchorElement>) => {
        onClick?.(event)
        if (event.defaultPrevented) return
        event.preventDefault()
        void openExternalUrl(href).catch(() => undefined)
      }}
    />
  )
}
