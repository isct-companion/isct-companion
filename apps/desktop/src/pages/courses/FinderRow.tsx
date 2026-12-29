import { Badge, Button, Checkbox, Group, NavLink, Text } from '@mantine/core'
import type { FinderRowView } from '@app/api/finder-query'
import type { CourseEligibility, FinderClash } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { creditText } from '@app/lib/academic'
import { clashText, clashesWithCourse } from '@app/lib/course-query'
import { Found, scheduleText } from './finder-text'
import { unavailable, type FinderSelection } from './use-finder-selection'
import { usePlanner } from './use-planner'

const ELIGIBILITY: Partial<Record<CourseEligibility['reason'], MessageKey>> = {
  undergraduateFirstYearUpperLevel: 'courses.notAvailableToRegularFirst',
  masterFirstSemesterHumanitiesUpperLevel: 'courses.availableToMastersStudentsFrom',
  graduateCourseApprovalRequired: 'courses.courseApprovalAfterTheResearch',
  leadershipWorkshopGradeRequired: 'courses.aLeadershipWorkshopGradeOf',
  doctoralFirstSemesterGenerallyRestricted: 'courses.generallyUnavailableDuringTheFirst',
  doctoralFirstSemesterRestricted: 'courses.notAvailableDuringTheFirst',
  separateApplicationRequired: 'courses.aSeparateCourseApplicationMust',
  ruleYearUnsupported: 'courses.thisRuleIsNotYet',
}

const eligibilityNote = ({ eligibility }: FinderRowView) => {
  const note = eligibility && ELIGIBILITY[eligibility.reason]
  return note && t(note)
}

/** Why the course cannot be taken; nothing for one that can. */
const refusal = (row: FinderRowView) =>
  unavailable(row)
    ? (eligibilityNote(row) ?? t('courses.notAvailableForThisStudy'))
    : undefined

/** ◎ required, ○ recommended; no mark where only 教務 names the course. */
const recommendationMark = (mark: string | null | undefined) => {
  if (mark === 'required') return '◎'
  return mark ? '○' : t('syncStatus.source.kyomu')
}

interface FinderRowProps {
  row: FinderRowView
  selection: FinderSelection
}

/** One search result: choosing it, its details, and adding it at once. */
export function FinderRow({ row, selection }: FinderRowProps) {
  const { panel, finder, openOffering } = usePlanner()
  const { course, matched } = row
  const placed = selection.placed(row)
  const saving = selection.saving(row)
  const refused = refusal(row)
  const open = panel?.kind === 'offering' && panel.row.course.id === course.id
  return (
    <>
      <Checkbox
        id={`finder-${course.id}`}
        aria-label={t('courses.select')}
        checked={selection.selected.has(course.id)}
        disabled={placed || Boolean(refused)}
        title={refused}
        onChange={() => selection.toggle(row)}
      />
      <NavLink
        component="button"
        type="button"
        data-course-details
        noWrap={false}
        active={open}
        opacity={placed ? 0.6 : undefined}
        label={<Found text={course.title} query={finder.page?.live ?? ''} />}
        description={
          <>
            <Text component="span" inherit ff="monospace" c="ink">
              {course.code}
            </Text>{' '}
            · {scheduleText(course)} · {course.quarters.join(' ')}
            {` · ${creditText(course.credits, t)}`}
            {matched.length > 0 && (
              <Text component="span" inherit c="accent">
                {' '}
                · {matched.join(' / ')}
              </Text>
            )}
            <CourseMarks row={row} clashes={placed ? [] : row.clashes} />
          </>
        }
        onClick={() => openOffering(row)}
      />
      {placed ? (
        <Text
          component="span"
          size="xs"
          flex="none"
          c={saving ? 'muted' : 'ok'}
          data-placed
          aria-busy={saving}
        >
          {saving ? t('courses.addedSaving') : t('courses.added')}
        </Text>
      ) : (
        <Button
          data-add-course
          size="compact-sm"
          variant="outline"
          disabled={selection.mutating || Boolean(refused)}
          title={refused}
          onClick={() => void selection.addCourses([course])}
        >
          {t('common.add')}
        </Button>
      )}
    </>
  )
}

interface CourseMarksProps {
  row: FinderRowView
  clashes: FinderClash[]
}

/** What speaks for or against taking the course, under its line of facts. */
function CourseMarks({ row, clashes }: CourseMarksProps) {
  const { recommended } = row
  const clash = clashText(clashes)
  const refused = refusal(row)
  const unsure = row.eligibility?.status === 'unknown' && eligibilityNote(row)
  if (!recommended && !clash && !refused && !unsure) return null
  return (
    <Group gap="space2" mt="space1" data-course-marks>
      {recommended && (
        <Badge color="warn" data-recommended>
          {recommended.group} {recommendationMark(recommended.mark)}
        </Badge>
      )}
      {clash && (
        <Badge
          maw="100%"
          color={clashesWithCourse(clashes) ? 'danger' : 'warn'}
          title={clash}
        >
          {clash}
        </Badge>
      )}
      {refused && (
        <Badge maw="100%" color="danger" title={refused}>
          {refused}
        </Badge>
      )}
      {unsure && (
        <Badge maw="100%" color="warn" title={unsure}>
          {unsure}
        </Badge>
      )}
    </Group>
  )
}
