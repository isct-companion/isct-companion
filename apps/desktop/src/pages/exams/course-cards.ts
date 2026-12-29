import type { ExamSubject, ExamView, LectureList } from '@app/generated/persistence'
import type { PapersSource } from './exam-queries'

/** One course of the list: when its exams are, and where its past papers are
 * read. An exam linked to no course, and a subject found on ScienceTokyoExam,
 * stand as a card of their own. */
export interface CourseCard {
  id: string
  courseId?: string
  title: string
  code: string
  instructor?: string
  color?: string | null
  /** The next first, then exam-week classes, then what is over. */
  exams: ExamView[]
  /** Every exam it has is over. */
  ended?: boolean
  papers?: PapersSource
}

export const courseCardId = (courseId: string) => `course:${courseId}`

export const coursePapers = (courseId: string): PapersSource => ({
  key: courseCardId(courseId),
  action: { kind: 'courseSubject', courseId },
})

export const subjectCard = ({ code, name }: ExamSubject): CourseCard => ({
  id: `subject:${code}`,
  title: name,
  code,
  exams: [],
  papers: {
    key: `subject:${code}`,
    action: { kind: 'subject', code, classId: null },
  },
})

const cardOfExam = (exam: ExamView): CourseCard => ({
  id: exam.courseId ? courseCardId(exam.courseId) : `exam:${exam.key}`,
  courseId: exam.courseId ?? undefined,
  title: exam.title || exam.code,
  code: exam.code,
  color: exam.color,
  exams: [],
  papers: exam.courseId ? coursePapers(exam.courseId) : undefined,
})

/** The quarter's courses in Core's order: by the next exam, then those with a
 * class in exam week, then the rest. */
export const courseCards = ({
  courses,
  exams,
  examGroups,
}: LectureList): CourseCard[] => {
  const cards = new Map<string, CourseCard>()
  const byKey = new Map(exams.map((exam) => [exam.key, exam]))
  const own = new Map(
    courses.map(({ id, title, code, instructor, color }): [string, CourseCard] => [
      courseCardId(id),
      {
        id: courseCardId(id),
        courseId: id,
        title,
        code,
        instructor,
        color,
        exams: [],
        papers: coursePapers(id),
      },
    ])
  )
  const place = (keys: readonly string[], ended: boolean) => {
    for (const key of keys) {
      const exam = byKey.get(key)
      if (!exam) continue
      const card = cardOfExam(exam)
      const placed = cards.get(card.id) ?? { ...(own.get(card.id) ?? card), ended }
      cards.set(card.id, { ...placed, exams: [...placed.exams, exam] })
    }
  }

  place(examGroups.upcomingKeys, false)
  place(examGroups.classKeys, false)
  const coming = new Set(cards.keys())
  place(examGroups.endedKeys, true)

  const rest = [...own].map(([id, card]) => cards.get(id) ?? card)
  const all = [...cards.values()]
  return [
    ...all.filter(({ id }) => coming.has(id)),
    ...rest.filter(({ id }) => !coming.has(id)),
    ...all.filter(({ id }) => !coming.has(id) && !own.has(id)),
  ]
}
