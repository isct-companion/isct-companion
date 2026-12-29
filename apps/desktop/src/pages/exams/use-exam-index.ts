import { useRef, useState } from 'react'
import { useScheduleQuery } from '@app/api/core-query'
import { useOpenPage } from '@app/features/navigation'
import type { ExamView, LectureList } from '@app/generated/persistence'
import { useClock } from '@app/hooks/use-clock'
import { useEntrance } from '@app/hooks/use-entrance'
import type { TermId } from '@app/lib/model'
import { useSubjectSearch } from './exam-queries'
import { useExamsPage } from './exams-page-context'
import { coursePapers, useRowPapers, type RowPapers } from './use-row-papers'

export type ExamEntry = { key: string; term: TermId; request: number }
export type ExamCourseEntry = { courseId: string; key: string }

export interface ExamIndexProps {
  active: boolean
  /** Past papers show only with a ScienceTokyoExam account. */
  connected: boolean
  /** The current quarter, where the list starts. */
  term: TermId
  /** An exam the address names. */
  entry: ExamEntry | null
  /** A course opened at its past papers, anew for each key. */
  course: ExamCourseEntry | null
}

type Selection = { exam: string } | { course: string }

export const examRow = (exam: ExamView) => `exam:${exam.key}`
export const courseRow = (courseId: string) => `course:${courseId}`
export const subjectRow = (code: string) => `subject:${code}`

const linked = (exam: ExamView) => Boolean(exam.courseId)

/** Core's groups in their order: exams to come, exam-week classes to come,
 * then what is over, the latest first. */
const examGroups = (schedule: Pick<LectureList, 'exams' | 'examGroups'> | undefined) => {
  const byKey = new Map(schedule?.exams.map((exam) => [exam.key, exam]))
  const examsOf = (keys: string[] = []) => keys.flatMap((key) => byKey.get(key) ?? [])
  const groups = schedule?.examGroups
  return {
    byKey,
    upcoming: examsOf(groups?.upcomingKeys),
    classes: examsOf(groups?.classKeys),
    ended: examsOf(groups?.endedKeys),
  }
}

/** The list's quarter, its search, the exam chosen, and every row in its
 * place. */
export function useExamIndex({ active, connected, term, entry, course }: ExamIndexProps) {
  const { place, reader } = useExamsPage()
  const { openExam } = useOpenPage()
  // The list stays mounted while another list and its paper are shown.
  const paperShown = place === 'exams' && reader.shown

  const [shownTerm, setShownTerm] = useState(term)
  const [query, setQuery] = useState('')
  // Nothing chosen yet shows the next exam.
  const [selection, setSelection] = useState<Selection>()
  // An exam chosen from this list enters its pane; one opened from another
  // page arrives with that page's transition instead.
  const [entering, setEntering] = useState<string>()
  const chosenHere = useRef(false)
  const [showEnded, setShowEnded] = useState(false)
  // An ended exam opened from elsewhere unfolds its group once.
  const [reveal, setReveal] = useState(false)
  const [lastTerm, setLastTerm] = useState(term)
  // The list follows the current quarter when it changes, then each exam
  // or course opened, wherever it was opened from.
  if (term !== lastTerm) {
    setLastTerm(term)
    setShownTerm(term)
  }

  const now = useClock(active)
  const list = useScheduleQuery({ kind: 'lectureList', term: shownTerm, now })
  const schedule = list.value
  const needle = query.trim()
  const search = useScheduleQuery(
    { kind: 'lectureSearch', term: shownTerm, query },
    Boolean(needle)
  ).value
  const hits = useSubjectSearch(needle, connected)

  const exams = examGroups(schedule)
  const coming = exams.upcoming.filter(linked)
  const findSelected = () => {
    if (!selection) return coming[0]
    if ('exam' in selection) return exams.byKey.get(selection.exam)
    // Classes the timetable lists in exam week are not exams.
    return [...coming, ...exams.ended, ...exams.classes].find(
      (exam) => exam.courseId === selection.course
    )
  }
  const selected = findSelected()
  const isShown = (exam: ExamView) =>
    needle
      ? search?.examKeys.includes(exam.key)
      : linked(exam) || exam.key === selected?.key
  const upcoming = exams.upcoming.filter(isShown)
  const classes = exams.classes.filter(isShown)
  const ended = exams.ended.filter(isShown)
  if (reveal && ended.some((exam) => exam.key === selected?.key)) {
    setReveal(false)
    setShowEnded(true)
  }
  // A search shows every match.
  const endedOpen = showEnded || Boolean(needle)

  const quarterCourses = schedule?.courses ?? []
  const arrived =
    selection && 'course' in selection && !selected ? selection.course : undefined
  // A course from another quarter, opened at its papers, stands above the list.
  const elsewhere =
    schedule && !quarterCourses.some(({ id }) => id === arrived) ? arrived : undefined
  // One whose only exam is over is still taken, and its papers still read.
  const withExam = new Set([...upcoming, ...classes].map((exam) => exam.courseId))
  const others = quarterCourses.filter(
    ({ id }) => !withExam.has(id) && (!needle || search?.courseIds.includes(id))
  )

  const rows = new Map<string, RowPapers>()
  if (connected) {
    for (const exam of [...upcoming, ...classes, ...(endedOpen ? ended : [])])
      if (exam.courseId) rows.set(examRow(exam), coursePapers(exam.courseId))
    if (elsewhere) rows.set(courseRow(elsewhere), coursePapers(elsewhere))
    for (const { id } of others) rows.set(courseRow(id), coursePapers(id))
  }
  for (const { code } of hits ?? [])
    rows.set(subjectRow(code), {
      key: `subject:${code}`,
      action: { kind: 'subject', code, classId: null },
    })
  const papers = useRowPapers({
    enabled: active && connected,
    rows,
    // The quarter's courses are read up front: how many papers each has
    // decides where it stands.
    upFront: [
      ...coming.flatMap((exam) => exam.courseId ?? []),
      ...quarterCourses.map(({ id }) => id),
    ],
    opensItself: (row) =>
      (arrived !== undefined && row === courseRow(arrived)) ||
      (selected !== undefined && row === examRow(selected)),
  })

  // Not yet answered, a course stays among the rest. The one opened from
  // elsewhere stays in sight whatever it has.
  const isWithout = ({ id }: { id: string }) =>
    !needle && id !== arrived && papers.row(courseRow(id)).count === 0
  // A subject whose papers already stand under a course is not found twice.
  const underCourses = new Set(
    [...upcoming, ...classes, ...ended]
      .map((exam) => exam.courseId)
      .concat(others.map(({ id }) => id))
      .map((id) => id && papers.papersOf(coursePapers(id).key)?.page?.subject.code)
  )
  const subjects = hits?.filter(({ code }) => !underCourses.has(code)) ?? []
  // A search on ScienceTokyoExam still on its way is not "nothing".
  const searching = Boolean(needle) && connected && !hits
  const nothing =
    ![upcoming, classes, ended, others, subjects].some((rows) => rows.length) &&
    !elsewhere

  const courseOnScreen = arrived ?? selected?.courseId
  const webKey =
    papers.latest ?? (courseOnScreen ? coursePapers(courseOnScreen).key : undefined)
  const webUrl = webKey ? papers.papersOf(webKey)?.page?.webUrl : undefined

  const arrive = (next: Selection, nextTerm: TermId) => {
    setSelection(next)
    setShownTerm(nextTerm)
    setQuery('')
    setReveal(true)
    papers.forgetLatest()
  }
  useEntrance(entry?.request, () => {
    if (!entry) return
    // The list already shows what was chosen in it.
    if (chosenHere.current) setSelection({ exam: entry.key })
    else arrive({ exam: entry.key }, entry.term)
    chosenHere.current = false
  })
  useEntrance(course?.key, () => {
    if (course) arrive({ course: course.courseId }, term)
  })

  const choose = (exam: ExamView) => {
    reader.close()
    papers.forgetLatest()
    const row = examRow(exam)
    if (exam.key === selected?.key) {
      papers.unfold(row)
      return
    }
    // The papers open until now stay, so the list does not move under the
    // pointer.
    papers.unfold(...papers.openRows, row)
    chosenHere.current = true
    setReveal(false)
    setEntering(exam.key)
    openExam(exam.key, exam.term)
  }
  /** A second press folds its papers, as on any other row. */
  const pressExam = (exam: ExamView) => {
    const row = examRow(exam)
    const again = exam.key === selected?.key && !paperShown && rows.has(row)
    if (again) papers.toggle(row)
    else choose(exam)
  }

  return {
    schedule,
    error: list.error,
    retry: list.retry,
    connected,
    shownTerm,
    showTerm: (next: TermId) => {
      setQuery('')
      setShownTerm(next)
    },
    query,
    setQuery,
    needle,
    searching,
    nothing,
    upcoming,
    classes,
    ended,
    endedOpen,
    toggleEnded: () => setShowEnded(!showEnded),
    withPapers: others.filter((course) => !isWithout(course)),
    withoutPapers: others.filter(isWithout),
    elsewhere: connected ? elsewhere : undefined,
    subjects,
    row: papers.row,
    toggleRow: papers.toggle,
    webUrl,
    selected,
    deselect: () => setSelection(undefined),
    pressExam,
    paperShown,
    entering: Boolean(selected && entering === selected.key),
    entered: () => setEntering(undefined),
  }
}
