import { DayPicker } from 'react-day-picker'
import type { DayPickerLocale } from 'react-day-picker/locale'
import { enGB } from 'react-day-picker/locale/en-GB'
import { ja } from 'react-day-picker/locale/ja'
import { zhCN } from 'react-day-picker/locale/zh-CN'
import { useSettings } from '@app/stores/settings'
import { intlLocale } from '@app/i18n/locale'
import styles from './month-calendar.module.scss'

const LOCALES: Record<string, DayPickerLocale> = { en: enGB, ja, zh: zhCN }

/** The picker counts in host-zone days, the app in civil dates: a date
 * keeps its year, month and day either way. */
const hostDay = (civil: string) => {
  const [year, month, day] = civil.split('-').map(Number)
  return new Date(year, month - 1, day)
}
const civilDay = (day: Date) =>
  [
    String(day.getFullYear()).padStart(4, '0'),
    String(day.getMonth() + 1).padStart(2, '0'),
    String(day.getDate()).padStart(2, '0'),
  ].join('-')

interface MonthCalendarProps {
  from: string
  to: string
  today: string
  onPick: (date: string) => void
}

/** One month to pick a date from, with the span now shown marked in it. The
 * system's own date picker cannot be placed, bordered or toggled, so this
 * goes in a `Popover`. */
export function MonthCalendar({ from, to, today, onPick }: MonthCalendarProps) {
  const { locale } = useSettings()
  return (
    <DayPicker
      className={styles.monthCalendar}
      mode="range"
      selected={{ from: hostDay(from), to: hostDay(to) }}
      defaultMonth={hostDay(from)}
      today={hostDay(today)}
      onDayClick={(day) => onPick(civilDay(day))}
      locale={LOCALES[locale] ?? enGB}
      weekStartsOn={1}
      showOutsideDays
      // Six weeks always, so the next-month button stays under the pointer.
      fixedWeeks
      autoFocus
      formatters={{
        formatCaption: (month) =>
          new Intl.DateTimeFormat(intlLocale(locale), {
            year: 'numeric',
            month: 'long',
          }).format(month),
        formatWeekdayName: (day) =>
          new Intl.DateTimeFormat(intlLocale(locale), {
            weekday: 'narrow',
          }).format(day),
      }}
    />
  )
}
