import type { ExamChoices, ExamOccasion, ExamRole } from '@app/generated/persistence'
import { t } from '@app/i18n'

// What the service lets a form offer, as the form's controls take it.

/** The academic years the service names, newest first; none when it names
 * no range. */
export const yearOptions = ({ limits: { earliestYear, latestYear } }: ExamChoices) =>
  earliestYear === null || latestYear === null
    ? []
    : Array.from({ length: latestYear - earliestYear + 1 }, (_, i) =>
        String(latestYear - i)
      )
export const occasionOptions = (occasions: ExamOccasion[]) =>
  occasions.map((value) => ({ value, label: t(`examShare.occasion.${value}`) }))
export const roleOptions = (roles: ExamRole[]) =>
  roles.map((value) => ({ value, label: t(`examShare.role.${value}`) }))
/** A field's longest text; a limit the service does not send is none. */
export const limitOf = (limit: number | null) => limit ?? undefined
