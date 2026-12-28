import type { SchoolWebTarget } from "../../generated/persistence";
import { notify } from "../../components/notifications/notify";
import { byName, FileName, fileSize, megabytes } from "./file-row";
import { fileFamily, listsAsFolder } from "../../lib/file-types";
import { pageOf, useCourseFile, type OpenPage } from "./course-file";
import { openStoredFile } from "./files";
import { useState } from "react";
import { t } from "../../i18n";
import { FileTile, LmsIcon } from "./LmsIcon";
import styles from "./lms.module.scss";
import { Button, UnstyledButton } from "@mantine/core";
import clsx from "clsx";

/**
 * A folder in the outline, and a ZIP shown exactly as one: the folder tile,
 * its name and a chevron, its files listed under it while open
 * (`InlineFolder`). `compact` is a folder's own file row, for a ZIP among a
 * folder's files. Without `open`/`onToggle` the row keeps its own state.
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
  compact = false,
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
  compact?: boolean;
}) {
  const [own, setOwn] = useState(false);
  const isOpen = open ?? own;
  return (
    <div className={clsx(styles.lmsFolder, isOpen && styles.open)}>
      <UnstyledButton
        className={compact ? styles.lmsFolderFile : styles.lmsItemRow}
        aria-expanded={isOpen}
        onClick={onToggle ?? (() => setOwn((value) => !value))}
      >
        <FileTile family="folder" />
        <span>
          <b>{title}</b>
          <small>{t("lms.folder")}</small>
        </span>
        <LmsIcon
          name="chevron"
          className={clsx(styles.lmsRowAction, styles.lmsFolderChevron)}
        />
      </UnstyledButton>
      {isOpen && (
        <InlineFolder
          url={url}
          courseId={courseId}
          limit={limit}
          openFile={openFile}
          openPage={openPage}
          archive={archive}
        />
      )}
    </div>
  );
}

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
    return (
      <p className={clsx(styles.lmsQuiet, styles.lmsFolderNote)}>
        {t("common.loading")}
      </p>
    );
  if (view.state === "tooLarge")
    return (
      <p className={clsx(styles.lmsQuiet, styles.lmsFolderNote)}>
        {t("lms.largerThanTheAutomaticDownload", { size: megabytes(limit) })}{" "}
        <Button variant="subtle" onClick={course.fetchNow}>
          {t("lms.download")} · {megabytes(view.bytes)}
        </Button>
      </p>
    );
  if (view.state === "ready")
    return (
      <p className={clsx(styles.lmsQuiet, styles.lmsFolderNote)}>
        {t("lms.thisArchiveIsTooLarge")}{" "}
        <Button
          variant="subtle"
          onClick={() =>
            void openStoredFile(view.path, false).catch((error) =>
              notify.error(error),
            )
          }
        >
          {t("lms.openWithDefaultApp")}
        </Button>
      </p>
    );
  if (view.state !== "folder" && view.state !== "archive")
    return (
      <p className={clsx(styles.lmsQuiet, styles.lmsFolderNote)}>
        {t("lms.thisFolderCouldNotBe")}{" "}
        {pageOf(view) && (
          <Button variant="subtle" onClick={() => openPage(pageOf(view)!)}>
            {t("common.openInLMS")}
          </Button>
        )}
      </p>
    );
  if (!view.files.length)
    return (
      <p className={clsx(styles.lmsQuiet, styles.lmsFolderNote)}>
        {t("lms.thisFolderIsEmpty")}
      </p>
    );
  return (
    <div className={styles.lmsFolderFiles}>
      {view.files.map((file) =>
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
            compact
          />
        ) : (
          <UnstyledButton
            className={styles.lmsFolderFile}
            key={file.url}
            onClick={(event) =>
              openFile(file.url, file.name, event.currentTarget)
            }
          >
            <FileTile family={fileFamily(byName(file.name))} />
            <FileName
              name={file.name}
              detail={"bytes" in file ? fileSize(file.bytes) : undefined}
            />
          </UnstyledButton>
        ),
      )}
    </div>
  );
}
