import { X } from "lucide-react";
import { createContext, useContext, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { t } from "../../i18n";
import { TitleRow } from "../TitleRow";
import "./reader.scss";
import { Tooltip } from "../ui";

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
      className="workspacePane lmsViewer"
      aria-label={t("lms.openedContent")}
    >
      <TitleRow className="workspaceToolPanel lmsReaderTools">
        {titleStart}
        <span className="lmsReaderTitle" title={title}>
          {siteName(title)}
        </span>
        <Tooltip label={t("common.close")}>
          <button
            type="button"
            className="lmsViewerClose"
            aria-label={`${t("common.close")} ${title}`}
            onClick={close}
          >
            <X
              size={14}
              strokeWidth={1.75}
              aria-hidden="true"
              focusable="false"
            />
          </button>
        </Tooltip>
      </TitleRow>
      {/* The document's own tools sit under the title row, which keeps only
          what the pane is and how to close it (as Codex's panes do). */}
      <div className="lmsReaderBar paneToolbar">
        <div className="lmsReaderToolSlot" ref={setHost} />
      </div>
      <ToolsHost.Provider value={host}>
        <div className="lmsViewerBody">{children}</div>
      </ToolsHost.Provider>
    </section>
  );
}

/** Standalone previews keep their own tools; embedded readers use the panel slot. */
export function ReaderTools({ children }: { children: ReactNode }) {
  const host = useContext(ToolsHost);
  return host ? createPortal(children, host) : children;
}
