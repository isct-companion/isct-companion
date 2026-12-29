import { Highlight } from '@mantine/core'
import { t, type MessageKey } from '@app/i18n'
import { DAYS, type Condition, type FinderCourse } from '@app/lib/course-query'

/** Core names the official filter groups in English; this table gives each
 * name its catalog key and leaves any other name as Core wrote it. */
const GROUP_NAMES: Record<string, MessageKey> = {
  'Course level': 'courses.finder.group.level',
  'Day / delivery': 'courses.finder.group.delivery',
  'Starting period': 'courses.finder.group.start',
  'Course category': 'courses.finder.group.category',
  'Requirement category': 'courses.finder.group.requirement',
  'Teaching language': 'courses.finder.group.language',
  'Official recommendations': 'courses.finder.group.recommended',
  'Other official filters': 'courses.finder.group.other',
}

const TAG: Partial<Record<Condition['type'], MessageKey>> = {
  time: 'courses.time',
  code: 'courses.code',
  dept: 'settings.main.department',
  level: 'courses.level',
  format: 'courses.format',
  lang: 'common.language',
  kind: 'courses.type',
  credits: 'courses.credits',
}

/** Conditions whose label is a name of its own, never a filter group's. */
const OWN_NAMES = new Set<Condition['type']>(['code', 'time', 'level', 'dept'])

/** How a schedule that is not a weekly slot reads. */
const SCHEDULE_KIND: Record<string, MessageKey> = {
  intensive: 'courses.finder.scheduleIntensive',
  seminar: 'courses.finder.scheduleSeminar',
  internship: 'courses.finder.scheduleInternship',
  tba: 'courses.finder.scheduleTba',
  'on-demand': 'courses.finder.scheduleOnDemand',
}

export const groupName = (name: string) =>
  GROUP_NAMES[name] ? t(GROUP_NAMES[name]) : name

export const conditionName = ({ type, label }: Condition) =>
  OWN_NAMES.has(type) ? label : groupName(label)

/** "Not", or the kind of condition, before its name. */
export const conditionTag = ({ type, exclude }: Condition) => {
  if (exclude) return t('courses.not')
  const tag = TAG[type]
  return tag && t(tag)
}

// `DAYS` is the syllabus's own day notation (月火水…), a data format the
// finder query also parses, so weekly slots keep it in every language.
const slotText = ({ kind, day, periods }: FinderCourse['schedule'][number]) => {
  if (kind === 'weekly' && day && periods)
    return `${DAYS[day - 1] ?? day}${periods[0]}-${periods[1]}`
  return SCHEDULE_KIND[kind] ? t(SCHEDULE_KIND[kind]) : kind
}

export const scheduleText = (course: FinderCourse) =>
  course.schedule.map(slotText).join(' ') || '—'

interface FoundProps {
  text: string
  query: string
}

/** `text`, marked where it holds what was searched for. */
export const Found = ({ text, query }: FoundProps) => (
  <Highlight
    component="span"
    inherit
    highlight={query}
    color="var(--warn-soft)"
    highlightStyles={{ color: 'inherit' }}
  >
    {text}
  </Highlight>
)
