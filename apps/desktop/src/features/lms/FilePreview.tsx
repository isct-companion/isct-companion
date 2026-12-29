import type {
  MaterialFailure,
  OpenedMaterial,
} from "@app/generated/persistence";
import { byName, FileRow, megabytes } from "./file-row";
import {
  pageOf,
  useCourseFile,
  type CourseFile,
  type OpenPage,
} from "./course-file";
import { ReaderMessage, ReaderTools } from "@app/features/reader/ReaderPane";
import { useEffect, useLayoutEffect, useState, type Ref } from "react";
import { assignRef } from "@mantine/hooks";
import { notify } from "@app/stores/notifications";
import { nativeOs } from "@app/api/desktop-bridge";
import { ExternalLink } from "@app/components/ExternalLink";
import { t, type MessageKey } from "@app/i18n";
import {
  downloadOnly,
  extension,
  fileFamily,
  previewOf,
  type FileFamily,
} from "@app/lib/file-types";
import { FileView } from "@app/features/reader/FileView";
import { FileTile, LmsIcon, type IconName } from "./LmsIcon";
import { openExternalUrl } from "@app/platform/external-url";
import {
  copyStoredFile,
  openMaterial,
  openStoredFile,
  shareStoredFile,
  previewKind,
} from "./files";
import {
  Button,
  Card,
  Center,
  Divider,
  Group,
  Popover,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import { IconButton } from "@app/components/ui";
import styles from "./lms.module.scss";
const revealLabel: MessageKey =
  nativeOs() === "macos" ? "web.showInFinder" : "web.showInFolder";
// Only macOS and Windows have a system Copy and Share for a file (file_share.rs).
const systemShare = nativeOs() === "macos" || nativeOs() === "windows";
const deniedNote: MessageKey =
  nativeOs() === "windows"
    ? "lms.windowsBlockedSavingToThe"
    : "lms.theSystemBlockedSavingTo";

/** What a failure tells the person, in their language. */
const failureNote: Record<MaterialFailure, MessageKey> = {
  login: "lmsFile.signInToTheLMS",
  network: "lmsFile.theFileCouldNotBe",
  timeout: "lmsFile.theFileCouldNotBe",
  cancelled: "lmsFile.theFileCouldNotBe",
  denied: deniedNote,
  invalid: "lmsFile.thisCantBeShownHere",
  unresolved: "lmsFile.thisCantBeShownHere",
};

/** The downloaded file an answer names: a file, or a ZIP shown as its files. */
const storedPath = (material: OpenedMaterial) =>
  material.state === "ready" || material.state === "archive"
    ? material.file.path
    : undefined;

/**
 * Opens an item or link where Core says it belongs: a file previews when the
 * app can show it and gets the file card otherwise, a school page opens in
 * its signed-in view (`openPage`), an outside page in the reader's web view
 * (`openWeb`).
 */
export function FilePreview({
  url,
  title,
  courseId,
  limit,
  inline = false,
  openPage,
  openWeb,
  openFile,
  onArchive,
}: {
  url: string;
  title: string;
  courseId: string;
  limit: number;
  /** The item's own text is shown above; a school page is then offered
   * rather than replacing it. */
  inline?: boolean;
  openPage: OpenPage;
  /** Shows a page outside the school sites in the reader. */
  openWeb: (url: string) => void;
  /** Opens one file of a folder or a ZIP in the reader. */
  openFile?: (url: string, name: string) => void;
  /** Core answered a ZIP whose address did not say so: its files belong in
   * the outline, as a folder's do. True when the outline took it. */
  onArchive?: () => boolean;
}) {
  const expected = previewKind(url);
  // A file of a type the reader cannot show waits for Download.
  const course = useCourseFile(url, courseId, limit, {
    download: !downloadOnly(url),
    readText: true,
  });
  const { view } = course;
  const page = view.state === "page" ? view : undefined;
  const web = view.state === "external" ? view.url : undefined;
  const archive = view.state === "archive";
  const [handedOff, setHandedOff] = useState(false);
  useEffect(() => {
    if (inline) return;
    if (page) openPage(page);
    else if (web) openWeb(web);
    else if (archive && onArchive?.()) setHandedOff(true);
    // Opening replaces this preview; it runs once per answer.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page?.site, page?.url, web, archive, inline]);
  const ready = view.state === "ready" ? view : undefined;
  const actions = <FileActions course={course} openPage={openPage} />;
  if (view.state === "loading")
    return (
      <>
        <ReaderTools>{actions}</ReaderTools>
        <ReaderMessage>{t("lms.loadingPreview")}</ReaderMessage>
      </>
    );
  if (view.state === "archive" && handedOff) return null;
  if (view.state === "folder" || view.state === "archive")
    return (
      <>
        {view.state === "archive" && <ReaderTools>{actions}</ReaderTools>}
        <Stack gap={0} p="space10">
          <CardHead
            family={view.state}
            title={title}
            meta={t("lms.countFiles", { count: view.files.length })}
          />
          <Divider my="space6" />
          {view.files.map((file) => (
            <FileRow
              key={file.url}
              name={file.name}
              bytes={"bytes" in file ? file.bytes : undefined}
              onOpen={() => openFile?.(file.url, file.name)}
            />
          ))}
          {!view.files.length && (
            <Text size="sm" c="muted">
              {t("lms.thisFolderIsEmpty")}
            </Text>
          )}
        </Stack>
      </>
    );
  if (view.state === "page") {
    return inline ? (
      <Button variant="subtle" onClick={() => openPage(view)}>
        {t("common.openInLMS")}
      </Button>
    ) : null;
  }
  if (view.state === "external") {
    return inline ? (
      <Button variant="subtle" onClick={() => openWeb(view.url)}>
        {t("lms.openPage")}
      </Button>
    ) : null;
  }
  // Before the file is on disk its address says whether it will preview;
  // once it is, Core's viewer does. A ZIP Core did not list (too many files,
  // too large, unreadable) and text over the limit open with another app.
  const card = (
    <Center flex={1} mih={320} px="spaceGutter" py="space11">
      <Card w="100%" maw={460} p="space10">
        <FileCard
          course={course}
          title={title}
          openPage={openPage}
          previewable={
            ready
              ? ready.viewer !== "tooLarge" && previewOf(ready.viewer) != null
              : Boolean(expected) && expected !== "archive"
          }
          note={
            ready?.viewer === "tooLarge"
              ? t("lms.thisTextFileExceedsThe")
              : ready && expected === "archive"
                ? t("lms.thisArchiveIsTooLarge")
                : undefined
          }
        />
      </Card>
    </Center>
  );
  if (!ready) return card;
  return (
    <FileView
      viewer={ready.viewer}
      path={ready.path}
      name={ready.name}
      title={title}
      text={ready.text}
      toolbar={actions}
      fallback={card}
      onBroken={() =>
        course.setView({
          state: "failed",
          reason: "network",
          page: ready.page,
          note: "lms.thisImageCantBeDisplayed",
        })
      }
    />
  );
}

/**
 * Secondary actions: Show in Finder, Copy and Share (once on disk), Open in
 * LMS, Open in browser.
 */
function FileActions({
  course,
  openPage,
  menu = false,
}: {
  course: CourseFile;
  openPage: OpenPage;
  /** In a file card: one labelled row per action, like a native menu. */
  menu?: boolean;
}) {
  const { url, courseId, view } = course;
  const local = view.state === "ready" || view.state === "archive";
  const page = pageOf(view);
  const withStored = async (act: (path: string) => Promise<void>) => {
    try {
      const path = storedPath(
        await openMaterial(courseId, url, { download: true }),
      );
      if (path) await act(path);
    } catch (error) {
      notify.error(error);
    }
  };
  const reveal = (open = false) =>
    withStored((path) => openStoredFile(path, !open));
  const copy = () =>
    withStored(async (path) => {
      await copyStoredFile(path);
      notify.info(t("lms.fileCopied"));
    });
  const share = (button: HTMLElement) => {
    const { x, y, width, height } = button.getBoundingClientRect();
    return withStored((path) => shareStoredFile(path, { x, y, width, height }));
  };
  const action = (
    text: MessageKey,
    icon: IconName,
    run: (button: HTMLElement) => void,
  ) => ({ text, icon, run });
  const actions = [
    // A file card offers it as its primary action instead.
    local &&
      !menu &&
      action("lms.openWithDefaultApp", "open", () => void reveal(true)),
    local && action(revealLabel, "folder", () => void reveal()),
    local && systemShare && action("lms.copyFile", "copy", () => void copy()),
    local &&
      systemShare &&
      action("common.share", "share", (button) => void share(button)),
    page && action("common.openInLMS", "page", () => openPage(page)),
    action(
      "common.openInBrowser",
      "external",
      () => void openExternalUrl(url).catch(notify.error),
    ),
  ].filter((entry) => !!entry);
  return menu ? (
    <Stack gap={0}>
      {actions.map(({ text, icon, run }) => (
        <Button
          key={text}
          variant="subtle"
          color="ink"
          justify="start"
          leftSection={<LmsIcon name={icon} size={14} />}
          onClick={(event) => run(event.currentTarget)}
        >
          {t(text)}
        </Button>
      ))}
    </Stack>
  ) : (
    <Group variant="tools">
      {actions.map(({ text, icon, run }) => (
        <IconButton
          variant="tool"
          key={text}
          label={t(text)}
          onClick={(event) => run(event.currentTarget)}
        >
          <LmsIcon name={icon} />
        </IconButton>
      ))}
    </Group>
  );
}

/** What a file or page is, at the head of the card about it. */
const CardHead = ({
  family,
  title,
  meta,
}: {
  family: FileFamily;
  title: string;
  meta?: string;
}) => (
  <Group gap="space6" wrap="nowrap">
    <FileTile family={family} large />
    <div className={styles.fileCardText}>
      <Title order={3} size="h2">
        {title}
      </Title>
      {meta && (
        <Text size="sm" c="muted">
          {meta}
        </Text>
      )}
    </div>
  </Group>
);

/** A page outside the school sites, for the system browser. */
const ExternalCard = ({ title, url }: { title: string; url: string }) => (
  <Stack gap="space6">
    <CardHead family="link" title={title} />
    <ExternalLink href={url}>{t("common.openInBrowser")}</ExternalLink>
  </Stack>
);

/** Name, size, state and one primary action for the file's current state. */
function FileCard({
  course,
  title,
  openPage,
  previewable,
  note: override,
}: {
  course: CourseFile;
  title: string;
  openPage: OpenPage;
  previewable: boolean;
  note?: string;
}) {
  const { url, view, limit } = course;
  const size = view.state === "tooLarge" ? megabytes(view.bytes) : "";
  // A downloaded file's own name knows its type; the LMS URL may not.
  const type = extension(view.state === "ready" ? byName(view.name) : url);
  const page = pageOf(view);
  const primary =
    view.state === "failed" && view.reason === "login" && page ? (
      <Button onClick={() => openPage(page)}>{t("lms.signInToLMS")}</Button>
    ) : view.state === "failed" &&
      ["unresolved", "invalid"].includes(view.reason) &&
      page ? (
      <Button onClick={() => openPage(page)}>{t("common.openInLMS")}</Button>
    ) : view.state === "failed" ? (
      <Button onClick={course.retry}>{t("common.retry")}</Button>
    ) : view.state === "tooLarge" ? (
      <Button
        leftSection={<LmsIcon name="download" size={14} />}
        onClick={course.fetchNow}
      >
        {previewable ? t("lms.preview") : t("lms.download")} · {size}
      </Button>
    ) : view.state === "ready" ? (
      <Button
        leftSection={<LmsIcon name="open" size={14} />}
        onClick={() =>
          void openStoredFile(view.path, false).catch((error) =>
            notify.error(error),
          )
        }
      >
        {t("lms.openWithDefaultApp")}
      </Button>
    ) : (
      <Button
        disabled={view.state === "loading"}
        leftSection={<LmsIcon name="download" size={14} />}
        onClick={course.fetchNow}
      >
        {t(view.state === "loading" ? "common.downloading" : "lms.download")}
      </Button>
    );
  const note =
    override ??
    (view.state === "failed"
      ? t(view.note ?? failureNote[view.reason])
      : view.state === "tooLarge"
        ? t("lms.largerThanTheAutomaticDownload", {
            size: megabytes(limit),
          })
        : view.state === "ready"
          ? t("lms.savedInYourCourseFolder")
          : t("lms.thisFileTypeCantBe"));
  return (
    <Stack gap="space6">
      <CardHead
        family={fileFamily(url)}
        title={title}
        meta={[type.toUpperCase(), size].filter(Boolean).join(" · ")}
      />
      <Text
        size="md"
        c={view.state === "failed" ? undefined : "muted"}
        role={view.state === "failed" ? "alert" : undefined}
      >
        {note}
      </Text>
      <Divider />
      <Stack gap="space4">
        {primary}
        <FileActions course={course} openPage={openPage} menu />
      </Stack>
    </Stack>
  );
}

/** Hands the popover an element already on the page as its target. */
function Anchor({ element, ref }: { element: Element; ref?: Ref<Element> }) {
  useLayoutEffect(() => {
    assignRef(ref, element);
    return () => void assignRef(ref, null);
  }, [element, ref]);
  return null;
}

/**
 * Files the app cannot preview stay in the outline: their card opens as a
 * popover at the clicked item instead of taking over the reading pane.
 */
export function FilePopover({
  url,
  title,
  courseId,
  limit,
  openPage,
  anchor,
  onClose,
}: {
  url: string;
  title: string;
  courseId: string;
  limit: number;
  openPage: OpenPage;
  anchor: Element;
  onClose: () => void;
}) {
  const course = useCourseFile(url, courseId, limit, { download: false });
  const { view } = course;
  // A school page opens where it belongs, as from the reader.
  useEffect(() => {
    if (view.state !== "page") return;
    onClose();
    openPage(view);
    // It runs once per answer.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view]);
  return (
    <Popover
      opened
      onChange={(opened) => !opened && onClose()}
      width={360}
      position="bottom-start"
      withRoles={false}
      trapFocus
    >
      <Popover.Target>
        <Anchor element={anchor} />
      </Popover.Target>
      <Popover.Dropdown p="spaceCard" role="dialog" aria-label={title}>
        {view.state === "external" ? (
          <ExternalCard title={title} url={view.url} />
        ) : (
          <FileCard
            course={course}
            title={title}
            openPage={(page) => {
              onClose();
              openPage(page);
            }}
            previewable={false}
          />
        )}
      </Popover.Dropdown>
    </Popover>
  );
}
