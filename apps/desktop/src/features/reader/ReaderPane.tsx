import { createContext, useContext, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { t } from "../../i18n";
import { TitleRow } from "../../components/TitleRow";
import styles from "./reader.module.scss";
import { CloseButton, Tooltip } from "@mantine/core";
import clsx from "clsx";

const ToolsHost = createContext<HTMLElement | null>(null);

/** A page opened by its bare address is named by its site: the address itself
 * stands in the bar below. */
const siteName = (title: string) =>
  /^https?:\/\/([^/?#]+)/i.exec(title)?.[1] ?? title;

/** The title row names the document; its tools share one bar below it,
 * and the reader under that owns scrolling. */
export function ReaderPane({
  title,
  titleStart,
  close,
  children,
}: {
  title: string;
  titleStart?: ReactNode;
  close: () => void;
  children: ReactNode;
}) {
  const [host, setHost] = useState<HTMLElement | null>(null);
  return (
    <section
      className={clsx(styles.workspacePane, styles.lmsViewer)}
      data-reader-pane
      aria-label={t("lms.openedContent")}
    >
      <TitleRow
        className={clsx(styles.workspaceToolPanel, styles.lmsReaderTools)}
      >
        {titleStart}
        <span className={styles.lmsReaderTitle} title={title}>
          {siteName(title)}
        </span>
        <Tooltip label={t("common.close")}>
          <CloseButton
            aria-label={`${t("common.close")} ${title}`}
            onClick={close}
          />
        </Tooltip>
      </TitleRow>
      {/* The document's own tools sit under the title row, which keeps only
          what the pane is and how to close it (as Codex's panes do). */}
      <div className={clsx(styles.lmsReaderBar, styles.paneToolbar)}>
        <div className={styles.lmsReaderToolSlot} ref={setHost} />
      </div>
      <ToolsHost.Provider value={host}>
        <div className={styles.lmsViewerBody}>{children}</div>
      </ToolsHost.Provider>
    </section>
  );
}

/** Standalone previews keep their own tools; embedded readers use the panel slot. */
export function ReaderTools({ children }: { children: ReactNode }) {
  const host = useContext(ToolsHost);
  return host ? createPortal(children, host) : children;
}
