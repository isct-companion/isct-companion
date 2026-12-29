import { Activity, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { PageLayerProvider, usePageLayer } from "./ui/page-layer";
import styles from "./page.module.scss";

/**
 * One retained page. `<Activity>` hides a page by hiding its own DOM, so a
 * popover, menu or modal portaled to `document.body` would stay on screen
 * with its effects disconnected: it could not close or move until the page
 * came back. Each page therefore owns an overlay layer inside its Activity,
 * and every portal on the page targets it, so overlays hide and
 * return with their page. A pane that retains its own hidden views (the
 * course slots on Lectures) nests one per view for the same reason.
 *
 * A nested layer is hosted inside the enclosing page's layer, not beside its
 * view: the view may sit in a pane with `contain` or a transform, which would
 * confine and clip anything positioned against the viewport. It is hidden
 * with its view instead.
 */
export function KeptPage({
  visible,
  children,
}: {
  visible: boolean;
  children: ReactNode;
}) {
  const parent = usePageLayer();
  // A node that exists from the first render, so no overlay ever mounts
  // into body first and has to move. Mantine's Portal makes its node in an
  // effect, which is too late for that.
  const [layer] = useState(() => {
    const node = document.createElement("div");
    node.className = styles.pageLayer!;
    return node;
  });
  const [attach] = useState(
    () => (host: HTMLDivElement | null) => host?.append(layer),
  );
  return (
    <>
      <Activity mode={visible ? "visible" : "hidden"}>
        <PageLayerProvider layer={layer}>{children}</PageLayerProvider>
        {!parent && <div className={styles.pageLayerHost} ref={attach} />}
      </Activity>
      {parent &&
        createPortal(
          <div
            className={styles.pageLayerHost}
            hidden={!visible}
            ref={attach}
          />,
          parent,
        )}
    </>
  );
}
