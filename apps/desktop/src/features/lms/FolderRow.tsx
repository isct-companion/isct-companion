import type { SchoolWebTarget } from "../../generated/persistence";
import { notify } from "../../stores/notifications";
import { FileRow, megabytes } from "./file-row";
import { listsAsFolder } from "../../lib/file-types";
import { pageOf, useCourseFile, type OpenPage } from "./course-file";
import { openStoredFile } from "./files";
import { useState, type ReactNode } from "react";
import { t } from "../../i18n";
import { FileTile, LmsIcon } from "./LmsIcon";
import styles from "./lms.module.scss";
import { Anchor, NavLink, Text } from "@mantine/core";

/**
 * A folder in the outline, and a ZIP shown exactly as one: the folder tile,
 * its name and a chevron, its files listed under it while open
 * (`InlineFolder`). Without `open`/`onToggle` the row keeps its own state.
 */
export function FolderRow({
  title,
  url,
  archive,
  courseId,
  limit,
  openFile,
  openPage,
  open,
  onToggle,
}: {
  title: string;
  url: string;
  /** A ZIP rather than an LMS folder (`InlineFolder`). */
  archive: boolean;
  courseId: string;
  limit: number;
  openFile: (url: string, name: string, anchor: Element) => void;
  openPage: (page: SchoolWebTarget) => void;
  open?: boolean;
  onToggle?: () => void;
}) {
  const [own, setOwn] = useState(false);
  return (
    <NavLink
      className={styles.lmsFileRow}
      component="button"
      type="button"
      title={title}
      label={title}
      description={t("lms.folder")}
      leftSection={<FileTile family="folder" />}
      rightSection={<LmsIcon name="chevron" />}
      opened={open ?? own}
      onChange={onToggle ?? setOwn}
      childrenOffset="space10"
    >
      {/* Mounted only while open: it downloads a ZIP to list it. */}
      <InlineFolder
        url={url}
        courseId={courseId}
        limit={limit}
        openFile={openFile}
        openPage={openPage}
        archive={archive}
      />
    </NavLink>
  );
}

const FolderNote = ({
  children,
  action,
  onAction,
}: {
  children: ReactNode;
  action?: ReactNode;
  onAction?: () => void;
}) => (
  <Text size="sm" c="muted" px="space6" py="space4">
    {children}{" "}
    {action && (
      <Anchor component="button" type="button" onClick={onAction}>
        {action}
      </Anchor>
    )}
  </Text>
);

/**
 * A folder's or a ZIP's files listed in the outline, under its own row, as
 * Core lists them (a folder's kept with it, else read from the LMS; a ZIP's
 * from the downloaded archive). Each file opens the way an outline item
 * does: previews in the reader, anything else as the popover card at the
 * clicked file.
 */
function InlineFolder({
  url,
  courseId,
  limit,
  openFile,
  openPage,
  archive = false,
}: {
  url: string;
  courseId: string;
  limit: number;
  openFile: (url: string, name: string, anchor: Element) => void;
  openPage: OpenPage;
  /** A ZIP rather than an LMS folder: downloaded to read its files, within
   * the automatic limit. A folder lists what Core kept or reads from the LMS. */
  archive?: boolean;
}) {
  const course = useCourseFile(url, courseId, limit, { download: archive });
  const { view } = course;
  if (view.state === "loading")
    return <FolderNote>{t("common.loading")}</FolderNote>;
  if (view.state === "tooLarge")
    return (
      <FolderNote
        action={`${t("lms.download")} · ${megabytes(view.bytes)}`}
        onAction={course.fetchNow}
      >
        {t("lms.largerThanTheAutomaticDownload", { size: megabytes(limit) })}
      </FolderNote>
    );
  if (view.state === "ready")
    return (
      <FolderNote
        action={t("lms.openWithDefaultApp")}
        onAction={() =>
          void openStoredFile(view.path, false).catch((error) =>
            notify.error(error),
          )
        }
      >
        {t("lms.thisArchiveIsTooLarge")}
      </FolderNote>
    );
  if (view.state !== "folder" && view.state !== "archive") {
    const page = pageOf(view);
    return (
      <FolderNote
        action={page && t("common.openInLMS")}
        onAction={() => page && openPage(page)}
      >
        {t("lms.thisFolderCouldNotBe")}
      </FolderNote>
    );
  }
  if (!view.files.length)
    return <FolderNote>{t("lms.thisFolderIsEmpty")}</FolderNote>;
  return view.files.map((file) =>
    listsAsFolder(file.url) ? (
      <FolderRow
        key={file.url}
        title={file.name}
        url={file.url}
        archive
        courseId={courseId}
        limit={limit}
        openFile={openFile}
        openPage={openPage}
      />
    ) : (
      <FileRow
        key={file.url}
        name={file.name}
        bytes={"bytes" in file ? file.bytes : undefined}
        onOpen={(row) => openFile(file.url, file.name, row)}
      />
    ),
  );
}
