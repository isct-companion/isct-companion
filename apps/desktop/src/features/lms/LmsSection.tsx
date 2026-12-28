import type { ReactNode } from "react";
import { ActionIcon, Tooltip, UnstyledButton, Group } from "@mantine/core";
import { Disclosure } from "../../components/ui";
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
import readerStyles from "../reader/reader.module.scss";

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
    <UnstyledButton
      className={clsx(styles.lmsItemRow, selected && styles.selected)}
      onClick={(event) => openMaterial(m, event.currentTarget)}
    >
      {picture ? (
        <PictureTile source={picture} courseId={courseId} />
      ) : (
        <FileTile family={family} />
      )}
      <span>
        <b>{m.title}</b>
        <small>{ext ? ext.toUpperCase() : (m.module ?? t("lms.file"))}</small>
      </span>
      <LmsIcon name="chevron" className={styles.lmsRowAction} />
    </UnstyledButton>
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
  const sectionNotes = notes.filter(
    (note) => note.section === `section-${section.id}`,
  );
  const row = (note: LocalFile) => (
    <UnstyledButton
      className={styles.lmsItemRow}
      key={note.id}
      onClick={() =>
        open({
          id: note.id,
          title: note.name.trim() || `${section.title} · ${t("lms.note")}`,
          kind: "note",
          section: note.section,
        })
      }
    >
      <FileTile family="note" />
      {/* The name is the note's first line; that it stays on
          this device is said once, in the note itself. */}
      <span>
        <b>{note.name.trim() || `${section.title} · ${t("lms.note")}`}</b>
      </span>
      <LmsIcon name="chevron" className={styles.lmsRowAction} />
    </UnstyledButton>
  );
  return (
    <>
      {sectionNotes[0] && row(sectionNotes[0])}
      {sectionNotes.length > 1 && (
        <Disclosure
          className={styles.lmsPreviousNotes}
          label={`${t("lms.previousNotes")} · ${sectionNotes.length - 1}`}
        >
          {sectionNotes.slice(1).map(row)}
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
  return (
    <section
      className={clsx(
        styles.lmsSection,
        reading && styles.reading,
        paged && lesson && styles.lmsLessonPage,
      )}
      data-reading-section={id}
      data-lesson={lesson ? section.id : undefined}
      data-page={paged ? section.id : undefined}
    >
      <Group gap="space3" wrap="nowrap" className={styles.lmsSectionHeading}>
        <h3>
          <UnstyledButton
            className={styles.lmsSectionToggle}
            aria-expanded={isOpen}
            aria-controls={`lms-panel-${section.id}`}
            onClick={() => (paged ? undefined : toggle())}
          >
            <LmsIcon name="chevron" className={styles.lmsSectionChevron} />
            {paged && lesson ? (
              <span className={styles.lmsLessonHead} title={section.title}>
                <span className={styles.lmsLessonNo}>
                  {lesson.label.padStart(2, "0")}
                </span>
                <span>{section.summary || section.title}</span>
              </span>
            ) : (
              <span>{section.title}</span>
            )}
            {items.length > 0 && <small>{items.length}</small>}
          </UnstyledButton>
        </h3>
        <Tooltip label={t("lms.newNote")}>
          <ActionIcon
            className={styles.lmsAddNote}
            disabled={notes.creatingNote}
            aria-label={`${t("lms.newNote")} · ${section.title}`}
            onClick={() => void notes.newNote(section)}
          >
            <LmsIcon name="plus" />
          </ActionIcon>
        </Tooltip>
      </Group>
      {isOpen && (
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
                  {item.kind === "page" && <h4>{item.title}</h4>}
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
          <SectionNotes section={section} notes={notes.notes} open={open} />
          {!section.summaryHtml && !items.length && (
            <p className={clsx(readerStyles.lmsQuiet, styles.lmsQuiet)}>
              {t("lms.noContentInThisSection")}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
