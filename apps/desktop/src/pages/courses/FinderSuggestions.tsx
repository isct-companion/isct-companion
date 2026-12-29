import { Combobox, Group, Text, type ComboboxStore } from '@mantine/core'
import { Check, ChevronRight } from 'lucide-react'
import { useEffect, useEffectEvent } from 'react'
import { t, type MessageKey } from '@app/i18n'
import type { Suggestion } from '@app/lib/course-query'
import {
  Found,
  conditionName,
  conditionTag,
  groupName,
  scheduleText,
} from './finder-text'
import type { FinderSelection } from './use-finder-selection'

const HEADINGS: Record<Suggestion['kind'], MessageKey> = {
  category: 'courses.filterCategories',
  condition: 'courses.conditions',
  course: 'common.courses',
  text: 'courses.search',
}

export const optionId = (index: number) => `course-finder-s${index}`

interface Option {
  suggestion: Suggestion
  /** Its place in the whole list, which the arrow keys walk. */
  index: number
}

/** Neighbours of one kind, under one heading. */
const groupByKind = (suggestions: readonly Suggestion[]) => {
  const groups: { kind: Suggestion['kind']; options: Option[] }[] = []
  suggestions.forEach((suggestion, index) => {
    const { kind } = suggestion
    const last = groups.at(-1)
    if (last?.kind === kind) last.options.push({ suggestion, index })
    else groups.push({ kind, options: [{ suggestion, index }] })
  })
  return groups
}

interface FinderSuggestionsProps {
  store: ComboboxStore
  suggestions: readonly Suggestion[]
  /** The store has moved the choice. */
  onChosen: () => void
  input: string
  selection: FinderSelection
}

/** The list under the field. It keeps one option chosen, and says which. */
export function FinderSuggestions({
  store,
  suggestions,
  onChosen,
  input,
  selection,
}: FinderSuggestionsProps) {
  // What was typed, marked where a suggestion holds it.
  const query = input.replace(/^!/, '').trim()
  const heading = (kind: Suggestion['kind']) =>
    t(kind === 'condition' && !input.trim() ? 'courses.common' : HEADINGS[kind])

  const choose = (index: number) => {
    store.selectOption(index)
    onChosen()
  }
  const chooseAgain = useEffectEvent(() =>
    choose(Math.max(0, store.getSelectedOptionIndex()))
  )
  // Here, not beside the field: the list is in the page only now, and a new
  // one keeps the place of the one it replaces.
  useEffect(() => chooseAgain(), [suggestions])

  return (
    <Combobox.Options mah={300} style={{ overflowY: 'auto' }}>
      {groupByKind(suggestions).map(({ kind, options }) => (
        <Combobox.Group key={options[0].index} label={heading(kind)}>
          {options.map(({ suggestion, index }) => (
            <Combobox.Option
              key={
                suggestion.kind === 'course' ? suggestion.row.course.id : suggestion.key
              }
              id={optionId(index)}
              value={String(index)}
              onMouseEnter={() => choose(index)}
            >
              <Group component="span" justify="space-between" gap="space5" wrap="nowrap">
                <SuggestionText
                  suggestion={suggestion}
                  query={query}
                  selection={selection}
                />
              </Group>
            </Combobox.Option>
          ))}
        </Combobox.Group>
      ))}
    </Combobox.Options>
  )
}

/** How many courses a suggestion leaves; Core sends -1 for an unknown count. */
const Count = ({ value }: { value: number }) =>
  value >= 0 && (
    <Text
      component="span"
      size="xs"
      c={value ? 'muted' : 'danger'}
      style={{ fontVariantNumeric: 'tabular-nums' }}
    >
      {value}
    </Text>
  )

interface SuggestionTextProps {
  suggestion: Suggestion
  query: string
  selection: FinderSelection
}

/** What one suggestion says, and what stands at its end. */
function SuggestionText({ suggestion, query, selection }: SuggestionTextProps) {
  switch (suggestion.kind) {
    case 'category':
      return (
        <>
          <span>{groupName(suggestion.label)}</span>
          <ChevronRight size={12} color="var(--muted)" aria-hidden />
        </>
      )
    case 'condition': {
      const tag = conditionTag(suggestion.condition)
      return (
        <>
          <span>
            {tag && (
              <Text component="span" size="xs" fw={500} c="muted" me="space3">
                {tag}
              </Text>
            )}
            <Found text={conditionName(suggestion.condition)} query={query} />
          </span>
          <Count value={suggestion.count} />
        </>
      )
    }
    case 'course':
      return <CourseSuggestion {...suggestion} query={query} selection={selection} />
    case 'text':
      return (
        <>
          <span>
            {suggestion.key.startsWith('!') ? t('courses.not') : t('courses.searchFor')} “
            {query}”
          </span>
          <Count value={suggestion.count} />
        </>
      )
  }
}

type CourseSuggestionProps = Extract<Suggestion, { kind: 'course' }> &
  Omit<SuggestionTextProps, 'suggestion'>

/** A course by its name. One the chosen filters leave out (`outside`) is
 * still offered, below the ones that fit and quieter. */
function CourseSuggestion({ row, outside, query, selection }: CourseSuggestionProps) {
  const { course } = row
  const chosen = selection.selected.has(course.id)
  const state = () => {
    if (selection.placed(row)) return t('courses.onTimetable')
    if (chosen) return t('courses.selected')
    return t(outside ? 'courses.finder.outsideFilters' : 'courses.enterToSelect')
  }
  return (
    <>
      <Text component="span" inherit c={outside ? 'muted' : undefined}>
        {chosen && (
          <Check
            size={12}
            color="var(--ok)"
            style={{ marginInlineEnd: 'var(--space-2)' }}
            aria-hidden
          />
        )}
        <Found text={course.title} query={query} />
        <Text component="span" size="xs" c="muted" ms="space3">
          <Found text={course.code} query={query} /> · {scheduleText(course)} ·{' '}
          {course.quarters.join(' ')}
        </Text>
      </Text>
      <Text component="span" size="xs" c="muted" flex="none">
        {state()}
      </Text>
    </>
  )
}
