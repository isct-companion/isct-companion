import { Combobox, Group, Kbd, Pill, PillsInput, Text, useCombobox } from '@mantine/core'
import { useHotkeys } from '@mantine/hooks'
import { useRef, useState, type ClipboardEvent, type KeyboardEvent } from 'react'
import type { FinderPage } from '@app/api/finder-query'
import { t } from '@app/i18n'
import type { Suggestion } from '@app/lib/course-query'
import { errorText } from '@app/lib/error-text'
import { ConditionPills } from './ConditionPills'
import { FinderSuggestions, optionId } from './FinderSuggestions'
import type { FinderSelection } from './use-finder-selection'
import { usePlanner } from './use-planner'

const NONE: readonly Suggestion[] = []

const KEY_HINTS = [
  { keys: '↑↓', hint: 'courses.finder.hintChoose' },
  { keys: '↵', hint: 'courses.finder.hintApply' },
  { keys: 'Tab', hint: 'courses.finder.hintComplete' },
  { keys: '!', hint: 'courses.finder.hintExclude' },
] as const

/** The pasted codes that were not chosen, by the reason. */
const refusedCodes = (page: FinderPage, quarter: string) =>
  [
    { reason: t('courses.notEligible'), codes: page.ineligibleCodes },
    {
      reason: t('courses.finder.notTaughtInQuarter', { quarter }),
      codes: page.otherQuarterCodes,
    },
    { reason: t('courses.notFound'), codes: page.missingCodes },
  ]
    .filter(({ codes }) => codes.length)
    .map(({ reason, codes }) => `${reason}: ${codes.join(', ')}`)
    .join(' · ')

interface FinderSearchProps {
  selection: FinderSelection
}

/**
 * The search field, in the way of a browser's address bar: type, pick a
 * suggestion, and conditions become pills. Same kind = or, different kinds =
 * and, "!" excludes.
 */
export function FinderSearch({ selection }: FinderSearchProps) {
  const { term, finder, searching, startSearch } = usePlanner()
  const { chosen, addSelected } = selection
  const { input } = finder
  const typed = input.trim()
  // A closed search keeps its conditions and shows none of them.
  const page = searching ? finder.page : undefined
  const suggestions = page?.suggestions ?? NONE

  const [open, setOpen] = useState(false)
  const opened = open && suggestions.length > 0
  /** The option the store is on, for `aria-activedescendant`: Mantine names it
   * only while it reads the keys itself. */
  const [option, setOption] = useState(0)
  const store = useCombobox({ opened, onOpenedChange: setOpen })
  const field = useRef<HTMLInputElement>(null)
  const composing = useRef(false)

  // Removed pills leave at once; committed ones show until Core answers.
  const factors = (page?.factors ?? [])
    .map(({ alts }) => alts.filter(({ key }) => finder.keys.includes(key)))
    .filter((alternatives) => alternatives.length)
  const shownKeys = new Set(factors.flat().map(({ key }) => key))
  const pending = searching ? finder.pending.filter((key) => !shownKeys.has(key)) : []

  const focusField = (event: globalThis.KeyboardEvent) => {
    if (!field.current?.offsetParent) return
    event.preventDefault()
    field.current.focus()
    field.current.select()
  }
  useHotkeys([['mod+K', focusField, { preventDefault: false }]], [], true)

  const nameOption = () => setOption(store.getSelectedOptionIndex())
  const chooseFirst = () => {
    store.resetSelectedOption()
    store.selectFirstOption()
    nameOption()
  }
  const commit = (key: string) => {
    finder.commit(key)
    store.resetSelectedOption()
    setOpen(false)
  }
  const apply = (suggestion: Suggestion | undefined) => {
    if (!suggestion) return
    // The text stays: several matches can be picked in a row.
    if (suggestion.kind === 'course') return selection.toggle(suggestion.row)
    if (suggestion.kind !== 'category') return commit(suggestion.key)
    finder.type(suggestion.key)
    chooseFirst()
    setOpen(true)
    field.current?.focus()
  }
  const moveChoice = (down: boolean) => {
    if (!suggestions.length) return
    if (!opened) {
      store.updateSelectedOptionIndex(down ? 0 : suggestions.length - 1)
      setOpen(true)
      return
    }
    if (down) store.selectNextOption()
    else store.selectPreviousOption()
    nameOption()
  }
  const enter = () => {
    if (!typed && chosen.length) addSelected()
    else if (opened) store.clickSelectedOption()
    else if (typed) commit(typed)
  }

  // The store moves the choice; the keys are read here, since Enter and Tab
  // mean more than Mantine's own handling knows, and it runs after ours
  // whatever ours did.
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const { key } = event
    // Enter or Tab that confirms a composition is the IME's, not a commit.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return
    if (key === 'Enter') {
      event.preventDefault()
      if (event.metaKey || event.ctrlKey) addSelected()
      else enter()
    } else if (key === 'ArrowDown' || key === 'ArrowUp') {
      event.preventDefault()
      moveChoice(key === 'ArrowDown')
    } else if (key === 'Tab' && typed && opened) {
      event.preventDefault()
      store.clickSelectedOption()
    } else if (key === 'Escape') {
      setOpen(false)
    } else if (key === 'Backspace' && !input && finder.keys.length) {
      finder.replace((current) => current.slice(0, -1))
    }
  }
  // While an IME composes, the text is shown but not searched; the
  // composition's end searches the field as it then reads, whichever order
  // the webview sends its input and composition events in.
  const onChange = (value: string, composingNow = false) => {
    startSearch()
    finder.type(value, !composing.current && !composingNow)
    chooseFirst()
    setOpen(true)
  }
  const paste = async (text: string, pasted: string) => {
    startSearch()
    try {
      const answer = await finder.paste(text)
      if (!answer) return
      if (!answer.pasteHandled) return onChange(pasted)
      selection.addPasted(answer.pasted)
      selection.setError(refusedCodes(answer, term.slice(5)))
    } catch (reason) {
      selection.setError(errorText(reason))
    }
  }
  const onPaste = (event: ClipboardEvent<HTMLInputElement>) => {
    event.preventDefault()
    const text = event.clipboardData.getData('text')
    const { selectionStart, selectionEnd } = event.currentTarget
    const before = input.slice(0, selectionStart ?? input.length)
    const after = input.slice(selectionEnd ?? input.length)
    void paste(text, before + text + after)
  }

  return (
    <Combobox
      store={store}
      keepMounted={false}
      onOptionSubmit={(index) => apply(suggestions[Number(index)])}
    >
      <Combobox.DropdownTarget>
        <PillsInput id="course-finder-input">
          <Pill.Group>
            <ConditionPills
              factors={factors}
              pending={pending}
              remove={(removed) =>
                finder.replace((current) => current.filter((key) => key !== removed))
              }
            />
            <Combobox.EventsTarget
              withKeyboardNavigation={false}
              withExpandedAttribute
              aria-activedescendant={opened ? optionId(option) : undefined}
            >
              <PillsInput.Field
                ref={field}
                value={input}
                aria-label={t('courses.findCourses')}
                title={t('courses.finder.pasteCodesHint')}
                spellCheck={false}
                // The pills on screen, not the keys: before the first search
                // the default keys have no pills yet and the box would be blank.
                placeholder={
                  factors.length || pending.length ? '' : t('courses.finder.searchBy')
                }
                onChange={(event) =>
                  onChange(
                    event.target.value,
                    (event.nativeEvent as InputEvent).isComposing
                  )
                }
                onCompositionStart={() => {
                  composing.current = true
                }}
                onCompositionEnd={(event) => {
                  composing.current = false
                  onChange(event.currentTarget.value)
                }}
                onKeyDown={onKeyDown}
                onPaste={onPaste}
                onFocus={() => {
                  startSearch()
                  setOpen(true)
                }}
                onBlur={() => setOpen(false)}
              />
            </Combobox.EventsTarget>
          </Pill.Group>
        </PillsInput>
      </Combobox.DropdownTarget>
      <Combobox.Dropdown>
        <FinderSuggestions
          store={store}
          suggestions={suggestions}
          onChosen={nameOption}
          input={input}
          selection={selection}
        />
        <Combobox.Footer>
          <Group gap="space6" c="muted">
            {KEY_HINTS.map(({ keys, hint }) => (
              <Text component="span" size="xs" key={keys}>
                <Kbd size="xs">{keys}</Kbd> {t(hint)}
              </Text>
            ))}
          </Group>
        </Combobox.Footer>
      </Combobox.Dropdown>
    </Combobox>
  )
}
