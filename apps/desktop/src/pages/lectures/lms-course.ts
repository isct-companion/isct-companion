import type { SharedRecords } from '@app/stores/shared-records'
import type { Course } from '@app/lib/model'

/** The LMS course a lecture is: the one it names, else the one of the same
 * offering, or the one it was imported from. */
export const lmsCourseOf = (records: SharedRecords['lmsCourses'], course: Course) =>
  records.find((item) => item.lmsId === course.lmsCourseId) ??
  records.find(
    (item) =>
      (course.offeringId && item.offeringId === course.offeringId) ||
      (course.source.provider === 'lms' &&
        String(item.lmsId) === course.source.externalId)
  )
