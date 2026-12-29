import { CalendarDays, ChevronLeft, ChevronRight } from 'lucide-react'
import { useState } from 'react'
import { Button, Group, Popover, Tooltip } from '@mantine/core'
import { MonthCalendar } from '@app/components/MonthCalendar'
import { IconButton } from '@app/components/ui'
import { t } from '@app/i18n'
import { addCivilDays, formatDay } from '@app/lib/civil-date'
import { useSettings } from '@app/stores/settings'

interface WeekPickerProps {
  /** The day the week was opened on, and today. */
  date: string
  today: string
  /** The first and last day the week shows. */
  from: string
  to: string
  isThisWeek: boolean
  /** Shows the week of `date`; without one, this week. */
  go: (date?: string) => void
}

/** The week before and after, and any date from the month. */
export function WeekPicker({ date, today, from, to, isThisWeek, go }: WeekPickerProps) {
  const { locale } = useSettings()
  const [picking, setPicking] = useState(false)
  const pick = (next: string) => {
    setPicking(false)
    go(next)
  }
  return (
    <Popover
      opened={picking}
      onChange={setPicking}
      position="bottom-start"
      withRoles={false}
    >
      <Popover.Target>
        <Group variant="tools" data-week-tools>
          <IconButton
            variant="tool"
            label={t('today.previousWeek')}
            onClick={() => go(addCivilDays(date, -7))}
          >
            <ChevronLeft aria-hidden />
          </IconButton>
          {/* The week shown is also where another date is picked. */}
          <Tooltip label={t('today.goToDate')}>
            <Button
              variant="tool"
              color="ink"
              leftSection={<CalendarDays size={14} aria-hidden />}
              aria-haspopup="dialog"
              aria-expanded={picking}
              onClick={() => setPicking(!picking)}
            >
              {formatDay(from, locale)} – {formatDay(to, locale)}
            </Button>
          </Tooltip>
          <IconButton
            variant="tool"
            label={t('today.nextWeek')}
            onClick={() => go(addCivilDays(date, 7))}
          >
            <ChevronRight aria-hidden />
          </IconButton>
          {!isThisWeek && (
            <Button variant="tool" color="accent" onClick={() => go()}>
              {t('today.backToThisWeek')}
            </Button>
          )}
        </Group>
      </Popover.Target>
      <Popover.Dropdown role="dialog" aria-label={t('today.goToDate')}>
        <MonthCalendar from={from} to={to} today={today} onPick={pick} />
      </Popover.Dropdown>
    </Popover>
  )
}
