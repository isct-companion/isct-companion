import type { ReactNode } from "react";
import { Group, NavLink, Text, Title, UnstyledButton } from "@mantine/core";
import { Disclosure, IconButton } from "../../components/ui";
import { t } from "../../i18n";
import { extension, fileFamily } from "../../lib/file-types";
import type { LessonItem, LocalFile } from "../../generated/persistence";
import type { Material, Workspace } from "../../lib/model";
import { safeUrl } from "./content";
import { PictureTile } from "./CoursePicture";
import { FolderRow } from "./FolderRow";
import { ForumActivity } from "./ForumActivity";
import { FileTile, LmsIcon } from "./LmsIcon";
import { RichContent, type LinkedFolders } from "./RichContent";
import type { useCourseNotes } from "./use-course-notes";
import type { CourseView } from "./use-course-view";
import { resourceFile, type useLmsReader } from "./use-lms-reader";
import type { Section } from "./use-outline-reading";
import styles from "./lms.module.scss";
import clsx from "clsx";

type Reader = ReturnType<typeof useLmsReader>;

function MaterialRow({
  material: m,
  isArchive,
  open,
  onToggle,
  selected,
  courseId,
  limit,
  reader: { openLink, openPage, openMaterial },
}: {
  material: Material;
  /** Core answered it as a ZIP though its address did not say so. */
  isArchive: boolean;
  /** Whether its files are listed under it, for a folder or a ZIP. */
  open: boolean;
  onToggle: () => void;
  selected: boolean;
  courseId: string;
  limit: number;
  reader: Pick<Reader, "openLink" | "openPage" | "openMaterial">;
}) {
  const family = fileFamily(m.resourceUrl || "", m.module);
  const ext = extension(m.resourceUrl || "");
  // A folder or a ZIP opens in place: its files list under its row.
  const archive = (family === "archive" && !!resourceFile(m)) || isArchive;
  const listed =
    m.module === "folder"
      ? safeUrl(m.url)
      : archive
        ? safeUrl(m.resourceUrl || m.url)
        : undefined;
  const picture = family === "image" ? resourceFile(m) : undefined;
  if (listed)
    return (
      <FolderRow
        title={m.title}
        url={listed}
        archive={archive}
        courseId={courseId}
        limit={limit}
        openFile={(fileUrl, name, anchor) => openLink(fileUrl, name, anchor)}
        openPage={(page) => openPage(page, m.title)}
        open={open}
        onToggle={onToggle}
      />
    );
  return (
    <NavLink
      className={styles.lmsFileRow}
      component="button"
      type="button"
      active={selected}
      title={m.title}
      label={m.title}
      description={ext ? ext.toUpperCase() : (m.module ?? t("lms.file"))}
      leftSection={
        picture ? (
          <PictureTile source={picture} courseId={courseId} />
        ) : (
          <FileTile family={family} />
        )
      }
      onClick={(event) => openMaterial(m, event.currentTarget)}
    />
  );
}

function SectionNotes({
  section,
  notes,
  open,
}: {
  section: Section;
  notes: LocalFile[];
  open: Reader["open"];
}) {
  const row = (note: LocalFile) => {
    // The name is the note's first line; that it stays on this device is said
    // once, in the note itself.
    const title = note.name.trim() || `${section.title} · ${t("lms.note")}`;
    return (
      <NavLink
        key={note.id}
        component="button"
        type="button"
        title={title}
        label={title}
        leftSection={<FileTile family="note" />}
        onClick={() =>
          open({ id: note.id, title, kind: "note", section: note.section })
        }
      />
    );
  };
  return (
    <>
      {notes[0] && row(notes[0])}
      {notes.length > 1 && (
        <Disclosure label={`${t("lms.previousNotes")} · ${notes.length - 1}`}>
          {notes.slice(1).map(row)}
        </Disclosure>
      )}
    </>
  );
}

/** Items in order, with labels of nothing but pictures that follow one
 * another as one run, which lies side by side. */
function pictureRuns(items: LessonItem[]): LessonItem[][] {
  const runs: LessonItem[][] = [];
  for (const item of items) {
    const last = runs.at(-1);
    if (item.picturesOnly && last?.[0].picturesOnly) last.push(item);
    else runs.push([item]);
  }
  return runs;
}

/** One outline section; in a lesson course, lessons are its pages. */
export function LmsSection({
  section,
  isOpen,
  toggle,
  paged,
  reading,
  hits,
  materials,
  searchText,
  selected,
  archiveItems,
  openFolders,
  toggleFolder,
  courseId,
  limit,
  locale,
  notes,
  reader,
  folders,
  children,
}: {
  section: Section;
  isOpen: boolean;
  toggle: () => void;
  paged: boolean;
  reading: boolean;
  selected?: string;
  archiveItems: string[];
  openFolders: string[];
  toggleFolder: (id: string) => void;
  courseId: string;
  limit: number;
  locale: Workspace["settings"]["locale"];
  notes: Pick<
    ReturnType<typeof useCourseNotes>,
    "notes" | "creatingNote" | "newNote"
  >;
  reader: Reader;
  folders: LinkedFolders;
  /** The section's assignments. */
  children: ReactNode;
} & Pick<CourseView, "hits" | "materials" | "searchText">) {
  const { open, openLink } = reader;
  const id = `section:${section.id}`;
  const items = section.items;
  const lesson = section.number != null ? section : undefined;
  const page = paged ? lesson : undefined;
  const sectionNotes = notes.notes.filter(
    (note) => note.section === `section-${section.id}`,
  );
  const empty =
    !section.summaryHtml &&
    !items.length &&
    !section.assignmentIds.length &&
    !sectionNotes.length;
  return (
    <section
      className={clsx(
        styles.lmsSection,
        reading && styles.reading,
        page && styles.lmsLessonPage,
      )}
      data-reading-section={id}
      data-lesson={lesson ? section.id : undefined}
      data-page={paged ? section.id : undefined}
    >
      <Group gap="space3" wrap="nowrap">
        <Title order={3} size="h2" flex={1} miw={0}>
          <UnstyledButton
            className={styles.lmsSectionToggle}
            aria-expanded={isOpen}
            aria-controls={`lms-panel-${section.id}`}
            onClick={() => (paged ? undefined : toggle())}
          >
            {page ? (
              <span className={styles.lmsLessonHead} title={section.title}>
                <span className={styles.lmsLessonNo}>
                  {page.label.padStart(2, "0")}
                </span>
                <span>{section.summary || section.title}</span>
              </span>
            ) : (
              <>
                <LmsIcon name="chevron" className={styles.lmsSectionChevron} />
                <span>{section.title}</span>
                {items.length > 0 && (
                  <Text component="span" size="xs" c="muted">
                    {items.length}
                  </Text>
                )}
              </>
            )}
          </UnstyledButton>
        </Title>
        {/* A lesson with nothing yet is its one line. */}
        {page && empty && (
          <Text size="sm" c="muted">
            {t("lms.noContentInThisSection")}
          </Text>
        )}
        <IconButton
          label={t("lms.newNote")}
          aria-label={`${t("lms.newNote")} · ${section.title}`}
          disabled={notes.creatingNote}
          onClick={() => void notes.newNote(section)}
        >
          <LmsIcon name="plus" />
        </IconButton>
      </Group>
      {isOpen && !(page && empty) && (
        <div id={`lms-panel-${section.id}`} className={styles.lmsSectionBody}>
          {section.summaryHtml && (
            <RichContent
              html={section.summaryHtml}
              courseId={courseId}
              openLink={openLink}
              folders={folders}
            />
          )}
          {pictureRuns(
            items.filter(
              (item) => !hits || hits.materials.has(item.materialId),
            ),
          ).map((run) => {
            const [item] = run;
            if (run.length > 1)
              return (
                <div className={styles.lmsPictureRun} key={item.materialId}>
                  {run.map((label) => (
                    <RichContent
                      key={label.materialId}
                      html={label.bodyHtml ?? ""}
                      courseId={courseId}
                      openLink={openLink}
                      folders={folders}
                    />
                  ))}
                </div>
              );
            const m = materials.get(item.materialId);
            if (item.kind === "forum")
              return m ? (
                <ForumActivity
                  key={m.id}
                  material={m}
                  item={item}
                  selected={selected}
                  locale={locale}
                  searchText={searchText}
                  open={open}
                  courseId={courseId}
                  openLink={openLink}
                  folders={folders}
                />
              ) : null;
            if (
              item.bodyHtml &&
              (item.kind === "page" || item.kind === "label")
            )
              return (
                <article
                  className={styles.lmsInlineActivity}
                  key={item.materialId}
                >
                  {/* Moodle names a label after its own text, so only pages get a heading. */}
                  {item.kind === "page" && (
                    <Title order={4} size="h2">
                      {item.title}
                    </Title>
                  )}
                  <RichContent
                    html={item.bodyHtml}
                    courseId={courseId}
                    openLink={openLink}
                    folders={folders}
                  />
                </article>
              );
            return m ? (
              <MaterialRow
                key={m.id}
                material={m}
                isArchive={archiveItems.includes(m.id)}
                open={openFolders.includes(m.id)}
                onToggle={() => toggleFolder(m.id)}
                selected={selected === m.id}
                courseId={courseId}
                limit={limit}
                reader={reader}
              />
            ) : null;
          })}
          {children}
          <SectionNotes section={section} notes={sectionNotes} open={open} />
          {empty && (
            <Text size="sm" c="muted" py="space4">
              {t("lms.noContentInThisSection")}
            </Text>
          )}
        </div>
      )}
    </section>
  );
}
