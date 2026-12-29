import { useState } from 'react'
import { useScheduleQuery } from '@app/api/core-query'
import { useClock } from '@app/hooks/use-clock'
import { useEntrance } from '@app/hooks/use-entrance'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import { courseCards, coursePapers, subjectCard, type CourseCard } from './course-cards'
import { useSubjectPapers, useSubjectSearch } from './exam-queries'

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

/** What the address names, or the card pressed here. */
type Selection = { exam: string } | { course: string } | { card: CourseCard }

const isChosen = (card: CourseCard, selection: Selection) => {
  if ('exam' in selection) return card.exams.some(({ key }) => key === selection.exam)
  if ('course' in selection) return card.courseId === selection.course
  return card.id === selection.card.id
}

/** The list's quarter, its search, the course chosen, and every card in its
 * place. */
export function useExamIndex({ active, connected, term, entry, course }: ExamIndexProps) {
  const [shownTerm, setShownTerm] = useState(term)
  const [query, setQuery] = useState('')
  // Nothing chosen yet shows the next exam's course.
  const [selection, setSelection] = useState<Selection>()
  // A course chosen from this list enters its pane; one opened from another
  // page arrives with that page's transition instead.
  const [entering, setEntering] = useState<string>()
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

  const quarter = schedule ? courseCards(schedule) : []
  const arrived = selection && 'course' in selection ? selection.course : undefined
  // A course from another quarter, opened at its papers, stands above the list.
  const isElsewhere =
    connected &&
    schedule &&
    arrived !== undefined &&
    !quarter.some(({ courseId }) => courseId === arrived)
  const elsewhere = isElsewhere ? coursePapers(arrived) : undefined
  // A subject found by a search stays open once the search is cleared.
  const pressed = selection && 'card' in selection ? selection.card : undefined
  const pressedSubject = pressed?.id.startsWith('subject:') ? pressed : undefined

  // Every course's papers are read up front: how many there are is on its card.
  const papersOf = useSubjectPapers(active && connected, [
    ...quarter.flatMap(({ papers }) => papers ?? []),
    ...(elsewhere ? [elsewhere] : []),
    ...(pressedSubject?.papers ? [pressedSubject.papers] : []),
  ])
  const papersIn = (card: CourseCard) => card.papers && papersOf(card.papers.key)
  /** How many there are, once the subject has answered. */
  const countOf = (card: CourseCard) => {
    const papers = papersIn(card)
    return papers?.subjects?.length === 0 ? 0 : papers?.page?.sets.length
  }

  const elsewhereCard = (): CourseCard[] => {
    if (!elsewhere) return []
    const subject = papersOf(elsewhere.key)?.page?.subject
    const title = subject?.name ?? t('common.loading')
    return [
      {
        id: elsewhere.key,
        courseId: arrived,
        title,
        code: subject?.code ?? '',
        exams: [],
        papers: elsewhere,
      },
    ]
  }
  const all = [...elsewhereCard(), ...quarter]
  const findSelected = () => {
    if (!selection)
      return quarter.find(
        ({ courseId, exams, ended }) => courseId && exams.length > 0 && !ended
      )
    return all.find((card) => isChosen(card, selection)) ?? pressedSubject
  }
  const selected = findSelected()

  const isListed = (card: CourseCard) => {
    if (!needle) return Boolean(card.courseId) || card === selected
    return (
      card.exams.some(({ key }) => search?.examKeys.includes(key)) ||
      Boolean(card.courseId && search?.courseIds.includes(card.courseId))
    )
  }
  const listed = all.filter(isListed)
  // Nothing to look at: no exam, and known to have no papers. A search shows
  // it, and so does opening it from another page.
  const isHidden = (card: CourseCard) =>
    !needle && !card.exams.length && card.courseId !== arrived && countOf(card) === 0

  // A subject whose papers already stand on a course's card is not found twice.
  const onCards = new Set(listed.map((card) => papersIn(card)?.page?.subject.code))
  const subjects = (hits ?? []).filter(({ code }) => !onCards.has(code)).map(subjectCard)
  // A search on ScienceTokyoExam still on its way is not "nothing".
  const searching = Boolean(needle) && connected && !hits

  const arrive = (next: Selection, nextTerm: TermId) => {
    setSelection(next)
    setShownTerm(nextTerm)
    setQuery('')
  }
  useEntrance(entry?.request, () => {
    if (entry) arrive({ exam: entry.key }, entry.term)
  })
  useEntrance(course?.key, () => {
    if (course) arrive({ course: course.courseId }, term)
  })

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
    nothing: !listed.length && !subjects.length,
    cards: listed.filter((card) => !isHidden(card)),
    hidden: listed.filter(isHidden),
    subjects,
    countOf,
    selected,
    selectedPapers: selected && papersIn(selected),
    choose: (card: CourseCard) => {
      if (card.id === selected?.id) return
      setSelection({ card })
      setEntering(card.id)
    },
    entering: Boolean(selected && entering === selected.id),
    entered: () => setEntering(undefined),
  }
}

export type ExamIndexState = ReturnType<typeof useExamIndex>
