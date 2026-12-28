import { useState, type ReactNode } from "react";
import {
  Bookmark,
  BookmarkCheck,
  Download,
  Flag,
  SquareArrowOutUpRight,
} from "lucide-react";
import { desktopBridge } from "../../api/native";
import { notify } from "../../stores/notifications";
import { notifyDownload } from "../../components/DownloadNotice";
import { Badge, Group, Stack } from "@mantine/core";
import { ErrorBanner, IconButton } from "../../components/ui";
import { FileView } from "../../features/reader/FileView";
import { ReaderPane, ReaderTools } from "../../features/reader/ReaderPane";
import type {
  ExamChoices,
  ExamLocalDocument,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { ReportDialog } from "./ExamDialogs";
import { loadChoices, type Call } from "./ExamList";
import clsx from "clsx";
import styles from "../../features/reader/reader.module.scss";

/** The opened document in the shared LMS reader frame, with its own tools.
 * Every type Core accepts shows here; the system application is one of
 * the tools. */
export function ExamReader({
  file,
  title,
  call,
  setFile,
  onLibraryChanged,
  close,
}: {
  file: ExamLocalDocument;
  title: string;
  call: Call;
  setFile: (update: (current: ExamLocalDocument) => ExamLocalDocument) => void;
  onLibraryChanged: () => void;
  close: () => void;
}) {
  /** The report form's choices while it is open. */
  const [reporting, setReporting] = useState<ExamChoices>();
  const [saving, setSaving] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const { document } = file;
  const openInApp = async () => {
    try {
      if (!desktopBridge?.examOpenFile) throw new Error(t("error.unavailable"));
      await desktopBridge.examOpenFile(file.path);
    } catch (error) {
      notify.error(error);
    }
  };
  // Keeps the opened version for offline use, then saves a copy to
  // Downloads under the name Core gives it.
  const download = async () => {
    setDownloading(true);
    try {
      if (!file.downloaded && !file.offline) {
        if (!desktopBridge?.examRetainFile)
          throw new Error(t("error.unavailable"));
        const changed = await desktopBridge.examRetainFile(
          document.id,
          file.path,
        );
        setFile((current) =>
          current.path === file.path
            ? { ...current, downloaded: true }
            : current,
        );
        if (changed) onLibraryChanged();
      }
      if (!desktopBridge?.examSaveCopy) throw new Error(t("error.unavailable"));
      // This save belongs to the click, even if its reader has since closed.
      notifyDownload(await desktopBridge.examSaveCopy(document.id, file.path));
    } catch (error) {
      notify.error(error);
    } finally {
      setDownloading(false);
    }
  };
  const save = async () => {
    setSaving(true);
    const answer = await call({
      kind: "save",
      saved: !file.saved,
      id: document.id,
    });
    setSaving(false);
    if (answer?.kind === "saved") {
      setFile((current) => ({ ...current, saved: answer.value }));
      if (answer.value !== file.saved) onLibraryChanged();
    }
  };
  const tool = (
    label: string,
    icon: ReactNode,
    onClick: () => void,
    { disabled = false, pressed = undefined as boolean | undefined } = {},
  ) => (
    <IconButton
      variant="tool"
      label={label}
      aria-pressed={pressed}
      disabled={disabled}
      onClick={onClick}
    >
      {icon}
    </IconButton>
  );
  const toolbar = (
    <div className={clsx(styles.lmsSourceBar, styles.lmsFileToolbar)}>
      <Group variant="tools">
        {file.offline && <Badge>{t("examShare.offline")}</Badge>}
        {tool(
          t("common.openInDefaultApp"),
          <SquareArrowOutUpRight size={15} strokeWidth={1.75} aria-hidden />,
          () => void openInApp(),
        )}
        {tool(
          t("examShare.download"),
          <Download size={15} strokeWidth={1.75} aria-hidden />,
          () => void download(),
          { disabled: downloading },
        )}
        {file.saved !== null &&
          tool(
            t(file.saved ? "examShare.unsave" : "examShare.save"),
            file.saved ? (
              <BookmarkCheck size={15} strokeWidth={1.75} aria-hidden />
            ) : (
              <Bookmark size={15} strokeWidth={1.75} aria-hidden />
            ),
            () => void save(),
            { disabled: file.offline || saving, pressed: file.saved },
          )}
        {tool(
          t("examShare.report"),
          <Flag size={15} strokeWidth={1.75} aria-hidden />,
          () => void loadChoices(call).then(setReporting),
          { disabled: file.offline },
        )}
      </Group>
    </div>
  );
  return (
    <ReaderPane title={title} close={close}>
      <Stack
        gap={0}
        className={clsx(styles.lmsDocument, styles.lmsFileDocument)}
      >
        <FileView
          key={file.path}
          viewer={file.viewer}
          path={file.path}
          name={document.fileName}
          title={title}
          toolbar={toolbar}
          fallback={
            <>
              <ReaderTools>{toolbar}</ReaderTools>
              <ErrorBanner>
                {t(
                  file.viewer === "tooLarge"
                    ? "lms.thisTextFileExceedsThe"
                    : "lms.thisFileTypeCantBe",
                )}
              </ErrorBanner>
            </>
          }
        />
      </Stack>
      {reporting && (
        <ReportDialog
          choices={reporting}
          close={() => setReporting(undefined)}
          submit={async (reason, detail) => {
            if (
              await call({ kind: "report", id: document.id, reason, detail })
            ) {
              setReporting(undefined);
              notify.info(t("examShare.reported"));
            }
          }}
        />
      )}
    </ReaderPane>
  );
}
