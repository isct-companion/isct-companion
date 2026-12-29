import { Box, Collapse, Group, Text, Toolbar } from '@mantine/core'
import { ChevronRight, Plus } from 'lucide-react'
import { Fragment, useId, useState, type KeyboardEvent } from 'react'
import { IconButton } from '@app/components/ui'
import { baseDuration } from '@app/generated/design/motion'
import { t } from '@app/i18n'
import type { TermId } from '@app/lib/model'
import { courseEditors } from '@app/stores/course-editors'
import styles from './courses.module.scss'

const yearOf = (term: TermId) => term.split('-')[0]
const quarterOf = (term: TermId) => term.split('-')[1]

interface YearQuarterPickerProps {
  terms: TermId[]
  selected: TermId
  current: TermId
  onSelect: (term: TermId) => void
}

/**
 * Every year, one of them open on its quarters. Clicking a year opens it
 * (hover does not, so the bar never shifts under a passing pointer); that
 * changes navigation, never the displayed schedule.
 * A Toolbar, whose arrow keys only move focus: a SegmentedControl's would
 * switch the quarter at every press, Tabs need a panel, and an Accordion's
 * keys run down, not along.
 */
export function YearQuarterPicker({
  terms,
  selected,
  current,
  onSelect,
}: YearQuarterPickerProps) {
  const id = useId()
  const [expanded, setExpanded] = useState(yearOf(current))
  const [lastSelected, setLastSelected] = useState(selected)
  if (selected !== lastSelected) {
    setLastSelected(selected)
    setExpanded(yearOf(selected))
  }
  const years = [...new Set(terms.map(yearOf))].sort().map((year) => ({
    year,
    quarters: terms.filter((term) => yearOf(term) === year),
    open: expanded === year,
    shown: yearOf(selected) === year,
  }))

  // Right enters an open year; on a closed one it opens it.
  const openByKey = (event: KeyboardEvent, year: string, open: boolean) => {
    if (open || (event.key !== 'ArrowRight' && event.key !== 'ArrowDown')) return
    event.preventDefault()
    event.stopPropagation()
    setExpanded(year)
  }

  return (
    <Toolbar
      withBorder={false}
      variant="light"
      loop={false}
      miw={0}
      classNames={{ root: styles.quarterPicker, toggle: styles.quarterToggle }}
      aria-label={t('common.quarter')}
    >
      {years.map(({ year, quarters, open, shown }) => (
        <Group
          key={year}
          gap={0}
          wrap="nowrap"
          className={styles.quarterYear}
          data-year={year}
          data-open={open || undefined}
          data-shown={shown || undefined}
        >
          <Toolbar.Toggle
            autoWidth
            px="space6"
            aria-expanded={open}
            aria-controls={`${id}-${year}`}
            onClick={() => setExpanded(year)}
            onKeyDown={(event: KeyboardEvent) => openByKey(event, year, open)}
          >
            {year}
            {shown && !open && (
              <Text
                component="span"
                fz="calc(var(--type-tick-size) * var(--text))"
                c="accent"
              >
                {quarterOf(selected)}
              </Text>
            )}
            {!open && <ChevronRight size={12} aria-hidden />}
          </Toolbar.Toggle>
          <Collapse
            orientation="horizontal"
            id={`${id}-${year}`}
            expanded={open}
            transitionDuration={baseDuration}
          >
            <Group gap={0} wrap="nowrap">
              <Toolbar.Divider />
              <Toolbar.ToggleGroup
                type="single"
                px="space3"
                aria-label={`${year} · ${t('common.quarter')}`}
                value={selected}
                // Pressing the quarter shown keeps it: one is always shown.
                onChange={(term) => onSelect((term as TermId) ?? selected)}
              >
                {quarters.map((term, index) => (
                  <Fragment key={term}>
                    {index > 0 && (
                      <Text
                        component="span"
                        c="muted"
                        opacity={0.45}
                        mx="space1"
                        aria-hidden
                      >
                        ·
                      </Text>
                    )}
                    <Toolbar.ToggleItem
                      autoWidth
                      h={22}
                      px="space4"
                      value={term}
                      aria-label={term.replace('-', ' ')}
                    >
                      {quarterOf(term)}
                      {term === current && (
                        <Box
                          component="i"
                          w={5}
                          h={5}
                          bdrs="xl"
                          bg="accent"
                          title={t('courses.currentQuarter')}
                        />
                      )}
                    </Toolbar.ToggleItem>
                  </Fragment>
                ))}
              </Toolbar.ToggleGroup>
            </Group>
          </Collapse>
        </Group>
      ))}
      <IconButton
        size={30}
        bd="1px dashed var(--line)"
        label={t('courses.addQuarter')}
        onClick={() => courseEditors.addTerm(true)}
      >
        <Plus size={14} aria-hidden />
      </IconButton>
    </Toolbar>
  )
}
