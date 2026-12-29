import { FileText } from 'lucide-react'
import { useState, type CSSProperties, type ReactNode } from 'react'
import { useLocalStorage } from '@mantine/hooks'
import { EmptyState, SegmentedControl, Badge, Stack, Group, Title } from '@mantine/core'
import type { SyllabusBook, SyllabusView } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { courseSyllabus } from '@app/api/course-syllabus'
import { useViewQuery } from '@app/api/view-query'
import { MoreToggle, Skeleton } from '@app/components/ui'
import { ReaderTools } from '@app/features/reader/ReaderPane'
import { SyllabusFrame } from './syllabus-frame'
import styles from './syllabus.module.scss'

/** Lessons shown before the rest is asked for. */
const LESSONS_SHOWN = 5

interface SyllabusProps {
  url?: string | null
  /** In a reader's pane, whose title names the syllabus and whose bar takes
   * the switch: no heading here, and the school's page fills the height. */
  embedded?: boolean
}

/**
 * The syllabus behind the link Core gives a course: Isct-Data's structured
 * copy in the app's own layout, or a line saying the school has not written
 * it, with a switch to the school's own page; that page alone while there is
 * no copy or it cannot be read. `key` it by course: a course opens folded.
 */
export function Syllabus({ url, embedded = false }: SyllabusProps) {
  // Kept from course to course: who reads the school's page reads it for all.
  const [view, setView] = useLocalStorage<'app' | 'school'>({
    key: 'isct-companion-syllabus-view',
    defaultValue: 'app',
    getInitialValueInEffect: false,
  })
  const { value, pending } = useViewQuery(
    ['courseSyllabus', url],
    () => courseSyllabus(url ?? ''),
    !!url,
    false
  )
  if (pending && value === undefined) return <Skeleton count={4} />
  if (!url || !value || value.kind === 'schoolPage')
    return <SyllabusFrame url={url} fill={embedded} />
  const arranged =
    value.kind === 'structured' ? (
      <SyllabusBody syllabus={value.syllabus} />
    ) : (
      <EmptyState size="sm" icon={<FileText />} description={t('syllabus.unwritten')} />
    )
  const choice = (
    <SegmentedControl
      size="xs"
      aria-label={t('syllabus.view')}
      value={view}
      onChange={(next) => setView(next === 'school' ? 'school' : 'app')}
      data={[
        { value: 'app', label: t('syllabus.view.app') },
        { value: 'school', label: t('syllabus.view.school') },
      ]}
    />
  )
  return (
    <Stack
      component="section"
      gap="space6"
      flex={embedded ? 1 : undefined}
      miw={0}
      data-syllabus
      aria-label={t('common.syllabus')}
    >
      {embedded ? (
        <ReaderTools>{choice}</ReaderTools>
      ) : (
        <Group component="header" justify="space-between" gap="space4" maw={720}>
          <Title order={3} size="h2">
            {t('common.syllabus')}
          </Title>
          {choice}
        </Group>
      )}
      {view === 'school' ? <SyllabusFrame url={url} fill={embedded} /> : arranged}
    </Stack>
  )
}

interface SyllabusBodyProps {
  syllabus: SyllabusView
}

function SyllabusBody({ syllabus }: SyllabusBodyProps) {
  const { textbooks, references, related, unread } = syllabus
  return (
    <Stack gap="space7" maw={720} className={styles.syllabus}>
      {(syllabus.summary || syllabus.keywords.length > 0) && (
        <Stack gap="space5" lh={1.65}>
          {syllabus.summary && <p>{syllabus.summary}</p>}
          <Group gap="space2" align="stretch" className={styles.syllabusKeywords}>
            {syllabus.keywords.map((word, index) => (
              <Badge key={index}>{word}</Badge>
            ))}
          </Group>
        </Stack>
      )}
      <Grading syllabus={syllabus} />
      <Part title={t('syllabus.prerequisites')} shown={!!syllabus.prerequisites}>
        <p className={styles.syllabusAsWritten}>{syllabus.prerequisites}</p>
      </Part>
      <Lessons lessons={syllabus.lessons} />
      <Books
        title={t('syllabus.textbooks')}
        books={textbooks}
        unread={unread.includes('textbooks')}
      />
      <Books
        title={t('syllabus.references')}
        books={references}
        unread={unread.includes('references')}
      />
      <Part title={t('syllabus.related')} shown={related.length > 0}>
        <Stack component="ul" gap="space4">
          {related.map((course, index) => (
            <li key={index} className={styles.syllabusRow}>
              <span>{course.title ?? course.code}</span>
              {course.title && <small>{course.code}</small>}
            </li>
          ))}
        </Stack>
      </Part>
      {syllabus.more.length > 0 && (
        <footer>
          <small>
            {t('syllabus.moreOnTheSchoolPage', {
              parts: syllabus.more.map((part) => t(`syllabus.${part}`)).join(' / '),
            })}
          </small>
        </footer>
      )}
    </Stack>
  )
}

interface GradingProps {
  syllabus: SyllabusView
}

function Grading({ syllabus }: GradingProps) {
  const { grading, passFail, gradingDiffers, unread } = syllabus
  const shares = grading.flatMap(({ percent }, rank) =>
    percent === null ? [] : [{ percent, rank }]
  )
  return (
    <Part
      title={t('syllabus.grading')}
      aside={passFail && <Badge color="accent">{t('syllabus.passFail')}</Badge>}
      shown={grading.length > 0 || passFail}
      unread={unread.includes('grading')}
    >
      {shares.length > 0 && (
        <div className={styles.syllabusShares} aria-hidden>
          {shares.map(({ percent, rank }) => (
            <i
              key={rank}
              style={{ flexGrow: percent, '--rank': rank } as CSSProperties}
            />
          ))}
        </div>
      )}
      <Stack component="ul" gap="space4">
        {grading.map((item, index) => (
          <li
            key={index}
            className={styles.syllabusShare}
            style={{ '--rank': index } as CSSProperties}
          >
            <i data-shared={item.percent !== null || undefined} aria-hidden />
            <span>{item.label}</span>
            {item.percent !== null && <b>{item.percent}%</b>}
          </li>
        ))}
      </Stack>
      {gradingDiffers && (
        <small className={styles.syllabusCaution}>{t('syllabus.gradingDiffers')}</small>
      )}
    </Part>
  )
}

function Lessons({ lessons }: Pick<SyllabusView, 'lessons'>) {
  const [all, setAll] = useState(false)
  const shown = all ? lessons : lessons.slice(0, LESSONS_SHOWN)
  const hidden = lessons.length - LESSONS_SHOWN
  // A research course's plan is one row for the whole quarter.
  const numbered = lessons.length > 1
  return (
    <Part
      title={t('syllabus.lessons')}
      aside={numbered && <small>{lessons.length}</small>}
      shown={lessons.length > 0}
    >
      <Stack
        component="ol"
        gap="space4"
        data-numbered={numbered || undefined}
        data-folded={shown.length < lessons.length || undefined}
      >
        {shown.map((lesson, index) => (
          <li key={index}>
            {numbered && <i>{index + 1}</i>}
            <span>{lesson.topic ?? lesson.work}</span>
            {lesson.topic && lesson.work && <small>{lesson.work}</small>}
          </li>
        ))}
      </Stack>
      {hidden > 0 && (
        <MoreToggle
          className={styles.syllabusMore}
          open={all}
          count={hidden}
          onToggle={() => setAll(!all)}
        />
      )}
    </Part>
  )
}

interface PartProps {
  title: string
  /** Beside the title. */
  aside?: ReactNode
  shown: boolean
  unread?: boolean
  children: ReactNode
}

/** One titled part; left out when the syllabus says nothing about it, but
 * not when what it says could not be read. */
function Part({ title, aside, shown, unread = false, children }: PartProps) {
  if (!shown && !unread) return null
  return (
    <Stack component="section" gap="space4" miw={0}>
      <Group component="header" align="baseline" gap="space4">
        <Title order={3} size="h2">
          {title}
        </Title>
        {aside}
      </Group>
      {shown && children}
      {unread && <small className={styles.syllabusCaution}>{t('syllabus.unread')}</small>}
    </Stack>
  )
}

interface BooksProps {
  title: string
  books: readonly SyllabusBook[]
  unread: boolean
}

function Books({ title, books, unread }: BooksProps) {
  return (
    <Part title={title} shown={books.length > 0} unread={unread}>
      <Stack component="ul" gap="space4">
        {books.map((book, index) => (
          <li key={index}>
            <span>{book.title}</span>
            {book.detail && <small>{book.detail}</small>}
            {book.isbn.length > 0 && <small>ISBN {book.isbn.join(' / ')}</small>}
          </li>
        ))}
      </Stack>
    </Part>
  )
}
