import { lookup, t } from '@app/i18n'
import type { ExamDocument, ExamSet, ExamTeacher } from '@app/generated/persistence'

/** Core names subjects in the content language. */
export const subjectNames = (document: ExamDocument) =>
  document.subjects.map(({ name }) => name).join(' / ')

/** An occasion's name: the one given for an `other` occasion, else the
 * code's label; a code this build does not know reads as "other". */
export const occasionName = (occasion: string | null, text = '') =>
  text ||
  (occasion === null
    ? undefined
    : (lookup(`examShare.occasion.${occasion}`) ?? t('examShare.occasion.other')))

/** A role's name, as `occasionName` for occasions. */
export const roleName = (role: string | null, text = '') =>
  text ||
  (role === null
    ? undefined
    : (lookup(`examShare.role.${role}`) ?? t('examShare.role.other')))

/** Who a sitting or document is from: every teacher, the names, or none
 * known. */
export const teacherLine = (item: { teachers: ExamTeacher[]; allTeachers: boolean }) =>
  item.allTeachers
    ? t('examShare.allTeachers')
    : item.teachers.map(({ name }) => name).join(' / ') || t('examShare.unknownTeacher')

/** A sitting's or document's occasion: "Quiz 3 B", else the file name. A
 * number only follows an occasion's name. */
export const occasionLabel = (
  item: Pick<ExamSet, 'occasion' | 'occasionText' | 'occasionNumber' | 'variant'>,
  fallback: string
) => {
  const name = occasionName(item.occasion, item.occasionText)
  return (
    [
      name && item.occasionNumber > 0 ? `${name} ${item.occasionNumber}` : name,
      item.variant,
    ]
      .filter(Boolean)
      .join(' ') || fallback
  )
}
export const documentOccasion = (document: ExamDocument) =>
  occasionLabel(document, document.fileName)

/** One document in full, as the reader's title. */
export const documentTitle = (document: ExamDocument) =>
  [
    subjectNames(document),
    document.academicYear,
    documentOccasion(document),
    roleName(document.role, document.roleText),
  ]
    .filter(Boolean)
    .join(' · ')
