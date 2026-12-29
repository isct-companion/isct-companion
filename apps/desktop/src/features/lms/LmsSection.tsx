import type { ReactNode } from 'react'
import { Group, NavLink, Text, Title, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { Disclosure, IconButton } from '@app/components/ui'
import { t } from '@app/i18n'
import { extension, fileFamily } from '@app/lib/file-types'
import type { LessonItem, LocalFile } from '@app/generated/persistence'
import type { Material } from '@app/lib/model'
import { safeUrl } from './content'
import { useCoursePage } from './course-page'
import { CourseText } from './CourseText'
import { PictureTile } from './CoursePicture'
import { FolderRow } from './FolderRow'
import { ForumActivity } from './ForumActivity'
import { FileTile, LmsIcon } from './LmsIcon'
import type { CourseNotes } from './use-course-notes'
import type { Section } from './use-course-view'
import { resourceFile } from './use-lms-reader'
import styles from './lms.module.scss'

interface MaterialRowProps {
  material: Material
}

function MaterialRow({ material: m }: MaterialRowProps) {
  const { course, reader } = useCoursePage()
  const file = m.resourceUrl || ''
  const family = fileFamily(file, m.module)
  // A folder or a ZIP opens in place: its files list under its row.
  const archive =
    (family === 'archive' && !!resourceFile(m)) || reader.archiveItems.includes(m.id)
  const picture = family === 'image' ? resourceFile(m) : undefined
  const folder = m.module === 'folder' ? m.url : archive && (file || m.url)
  const listed = folder ? safeUrl(folder) : undefined
  if (listed)
    return (
      <FolderRow
        title={m.title}
        url={listed}
        archive={archive}
        open={reader.openFolders.includes(m.id)}
        onToggle={() => reader.toggleFolder(m.id)}
      />
    )
  return (
    <NavLink
      className={styles.lmsFileRow}
      component="button"
      type="button"
      active={reader.opened?.id === m.id}
      title={m.title}
      label={m.title}
      description={extension(file).toUpperCase() || (m.module ?? t('lms.file'))}
      leftSection={
        picture ? (
          <PictureTile source={picture} courseId={course.id} />
        ) : (
          <FileTile family={family} />
        )
      }
      onClick={(event) => reader.openMaterial(m, event.currentTarget)}
    />
  )
}

interface SectionNotesProps {
  section: Section
  notes: LocalFile[]
}

function SectionNotes({ section, notes }: SectionNotesProps) {
  const { reader } = useCoursePage()
  const row = (note: LocalFile) => {
    // The name is the note's first line; that it stays on this device is said
    // once, in the note itself.
    const title = note.name.trim() || `${section.title} · ${t('lms.note')}`
    return (
      <NavLink
        key={note.id}
        component="button"
        type="button"
        title={title}
        label={title}
        leftSection={<FileTile family="note" />}
        onClick={() =>
          reader.open({ id: note.id, title, kind: 'note', section: note.section })
        }
      />
    )
  }
  return (
    <>
      {notes[0] && row(notes[0])}
      {notes.length > 1 && (
        <Disclosure label={`${t('lms.previousNotes')} · ${notes.length - 1}`}>
          {notes.slice(1).map(row)}
        </Disclosure>
      )}
    </>
  )
}

/** Items in order, with labels of nothing but pictures that follow one
 * another as one run, which lies side by side. */
const pictureRuns = (items: LessonItem[]): LessonItem[][] => {
  const runs: LessonItem[][] = []
  for (const item of items) {
    const last = runs.at(-1)
    if (item.picturesOnly && last?.[0].picturesOnly) last.push(item)
    else runs.push([item])
  }
  return runs
}

interface SectionItemProps {
  item: LessonItem
}

function SectionItem({ item }: SectionItemProps) {
  const material = useCoursePage().view.materials.get(item.materialId)
  if (item.kind === 'forum')
    return material ? <ForumActivity material={material} item={item} /> : null
  if (item.bodyHtml && (item.kind === 'page' || item.kind === 'label'))
    return (
      <article className={styles.lmsInlineActivity}>
        {/* Moodle names a label after its own text, so only pages get a heading. */}
        {item.kind === 'page' && (
          <Title order={4} size="h2">
            {item.title}
          </Title>
        )}
        <CourseText html={item.bodyHtml} />
      </article>
    )
  return material ? <MaterialRow material={material} /> : null
}

interface LmsSectionProps {
  section: Section
  isOpen: boolean
  toggle: () => void
  /** The lessons are the outline's pages; none of its sections folds. */
  paged: boolean
  reading: boolean
  notes: CourseNotes
  /** The section's assignments. */
  children: ReactNode
}

/** One outline section; in a lesson course, lessons are its pages. */
export function LmsSection({
  section,
  isOpen,
  toggle,
  paged,
  reading,
  notes,
  children,
}: LmsSectionProps) {
  const { hits } = useCoursePage().view
  const id = `section:${section.id}`
  const { items } = section
  const shownItems = items.filter((item) => !hits || hits.materials.has(item.materialId))
  const lesson = section.number != null ? section : undefined
  const page = paged ? lesson : undefined
  const sectionNotes = notes.notes.filter(
    (note) => note.section === `section-${section.id}`
  )
  const empty =
    !section.summaryHtml &&
    !items.length &&
    !section.assignmentIds.length &&
    !sectionNotes.length
  return (
    <section
      className={clsx(
        styles.lmsSection,
        reading && styles.reading,
        page && styles.lmsLessonPage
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
                <span className={styles.lmsLessonNo}>{page.label.padStart(2, '0')}</span>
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
            {t('lms.noContentInThisSection')}
          </Text>
        )}
        <IconButton
          label={t('lms.newNote')}
          aria-label={`${t('lms.newNote')} · ${section.title}`}
          disabled={notes.creating}
          onClick={() => void notes.create(section)}
        >
          <LmsIcon name="plus" />
        </IconButton>
      </Group>
      {isOpen && !(page && empty) && (
        <div id={`lms-panel-${section.id}`} className={styles.lmsSectionBody}>
          {section.summaryHtml && <CourseText html={section.summaryHtml} />}
          {pictureRuns(shownItems).map((run) =>
            run.length > 1 ? (
              <div className={styles.lmsPictureRun} key={run[0].materialId}>
                {run.map((label) => (
                  <CourseText key={label.materialId} html={label.bodyHtml ?? ''} />
                ))}
              </div>
            ) : (
              <SectionItem key={run[0].materialId} item={run[0]} />
            )
          )}
          {children}
          <SectionNotes section={section} notes={sectionNotes} />
          {empty && (
            <Text size="sm" c="muted" py="space4">
              {t('lms.noContentInThisSection')}
            </Text>
          )}
        </div>
      )}
    </section>
  )
}
