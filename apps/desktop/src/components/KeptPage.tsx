import { Activity, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { PageLayerProvider, usePageLayer } from './ui/page-layer'
import styles from './page.module.scss'

interface KeptPageProps {
  visible: boolean
  children: ReactNode
}

/**
 * One retained page. `<Activity>` hides only a page's own DOM: an overlay
 * portaled to `document.body` would stay on screen, unable to close. So each
 * page owns an overlay layer inside its Activity, which every portal on the
 * page targets. A pane that retains hidden views nests one per view.
 *
 * A nested layer is hosted in the enclosing page's layer, not beside its view:
 * a pane with `contain` or a transform would clip what is fixed to the window.
 */
export function KeptPage({ visible, children }: KeptPageProps) {
  const parent = usePageLayer()
  // A node that exists from the first render, so no overlay ever mounts
  // into body first and has to move. Mantine's Portal makes its node in an
  // effect, which is too late for that.
  const [layer] = useState(() => {
    const node = document.createElement('div')
    node.className = styles.pageLayer!
    return node
  })
  const [attach] = useState(() => (host: HTMLDivElement | null) => host?.append(layer))
  return (
    <>
      <Activity mode={visible ? 'visible' : 'hidden'}>
        <PageLayerProvider layer={layer}>{children}</PageLayerProvider>
        {!parent && <div className={styles.pageLayerHost} ref={attach} />}
      </Activity>
      {parent &&
        createPortal(
          <div className={styles.pageLayerHost} hidden={!visible} ref={attach} />,
          parent
        )}
    </>
  )
}
