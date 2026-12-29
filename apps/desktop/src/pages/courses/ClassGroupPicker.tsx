import { SegmentedControl, Stack, Text } from '@mantine/core'
import type { NoticeDialog } from '@app/components/confirm'
import { t } from '@app/i18n'
import { classGroupLabel, semesterLabel } from '@app/lib/alternation'
import { shownDate } from '@app/lib/civil-date'
import type { ClassGroup, ClassGroupChoice } from '@app/lib/model'

const GROUPS = ['red', 'white'] as const

/** "2026/10/16 is the Red group's exercise", to help recognise one's group. */
const nextHint = (choice: ClassGroupChoice): string | undefined => {
  const next = choice.next
  if (!next || next.turn === 'all') return undefined
  return t(
    next.session === 'lab' ? 'courses.dateIsTheGroupSLab' : 'courses.dateIsTheGroupS',
    {
      date: shownDate(next.date),
      group: classGroupLabel(next.turn),
      course: next.courseTitle,
    }
  )
}

const unlisted = (choice: ClassGroupChoice): boolean =>
  choice.courses.some((course) => !course.scheduled)

interface ClassGroupSwitchProps {
  choice: ClassGroupChoice
  onChange: (group: ClassGroup) => void
}

/** Red/white switch for one semester, shown in a physics course's details. */
export function ClassGroupSwitch({ choice, onChange }: ClassGroupSwitchProps) {
  return (
    <Stack gap="space2">
      <SegmentedControl
        size="xs"
        value={choice.group ?? ''}
        onChange={(value) => onChange(value as ClassGroup)}
        data={GROUPS.map((group) => ({
          value: group,
          label: classGroupLabel(group),
        }))}
      />
      <Text size="xs" c="muted">
        {semesterLabel(choice.terms)}
        {unlisted(choice) ? ` · ${t('courses.thisClasssDatesAreNot')}` : ''}
      </Text>
    </Stack>
  )
}

/** Asked once after an LMS pull adds 物理学演習・実験 without a chosen group. */
export const classGroupDialog = (
  choice: ClassGroupChoice,
  choose: (group: ClassGroup) => void,
  later: () => void
): NoticeDialog => {
  const hint = nextHint(choice)
  return {
    id: `physics:${choice.semester}`,
    title: `${t('courses.physicsGroup')} · ${semesterLabel(choice.terms)}`,
    message: (
      <Stack gap="space5">
        <Text size="sm">{t('courses.andMeetEveryOtherWeek')}</Text>
        <Text size="sm" fw={600}>
          {choice.courses.map((course) => course.title).join(' · ')}
        </Text>
        {hint && <Text size="sm">{hint}</Text>}
        {unlisted(choice) && (
          <Text size="xs" c="muted">
            {t('courses.thisClasssDatesAreNot')}
          </Text>
        )}
        <Text size="xs" c="muted">
          {t('courses.youCanChangeThisLater')}
        </Text>
      </Stack>
    ),
    choices: [
      { id: 'later', label: t('common.later'), variant: 'subtle' },
      ...GROUPS.map((group) => ({
        id: group,
        label: classGroupLabel(group),
        variant: 'light' as const,
      })),
    ],
    onChoice: (picked) => {
      if (picked === 'red' || picked === 'white') choose(picked)
      else later()
    },
  }
}
