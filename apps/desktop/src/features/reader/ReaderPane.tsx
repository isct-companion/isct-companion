import { createContext, useContext, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { t } from "../../i18n";
import { TitleRow } from "../../components/TitleRow";
import styles from "./reader.module.scss";
import {
  CloseButton,
  Group,
  ScrollArea,
  Stack,
  Text,
  Tooltip,
} from "@mantine/core";

const ToolsHost = createContext<HTMLElement | null>(null);

/** A page opened by its bare address is named by its site: the address itself
 * stands in the bar below. */
const siteName = (title: string) =>
  /^https?:\/\/([^/?#]+)/i.exec(title)?.[1] ?? title;

/** The title row names the document. Its tools share one bar below it with
 * Close, which up there would stand beside the window's own. The reader under
 * that owns scrolling. */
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
    <Stack
      component="section"
      gap={0}
      miw={0}
      mih={0}
      className={styles.lmsViewer}
      data-reader-pane
      aria-label={t("lms.openedContent")}
    >
      <TitleRow>
        {titleStart}
        <h2 title={title}>{siteName(title)}</h2>
      </TitleRow>
      <Group variant="bar" wrap="nowrap">
        <Group
          flex={1}
          miw={0}
          gap="space4"
          justify="safe center"
          ref={setHost}
        />
        <Tooltip label={t("common.close")}>
          <CloseButton
            aria-label={`${t("common.close")} ${title}`}
            onClick={close}
          />
        </Tooltip>
      </Group>
      <ToolsHost.Provider value={host}>
        <ScrollArea
          flex={1}
          mih={0}
          classNames={{ content: styles.lmsViewerContent }}
        >
          {children}
        </ScrollArea>
      </ToolsHost.Provider>
    </Stack>
  );
}

/** What a document adds to the pane's bar. Outside a pane it stands in
 * place. */
export function ReaderTools({ children }: { children: ReactNode }) {
  const host = useContext(ToolsHost);
  return host ? createPortal(children, host) : children;
}

/** The one line in a document's place, such as while it loads. */
export const ReaderMessage = ({
  role,
  children,
}: {
  role?: "status";
  children: ReactNode;
}) => (
  <Text size="sm" c="muted" ta="center" px="space9" py={40} role={role}>
    {children}
  </Text>
);
