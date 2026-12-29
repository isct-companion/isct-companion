import {
  Combobox,
  Group,
  Highlight,
  Kbd,
  Pill,
  PillsInput,
  Text,
  useCombobox,
  type ComboboxStore,
} from "@mantine/core";
import { useHotkeys } from "@mantine/hooks";
import { Check, ChevronRight } from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { RemovablePill } from "../../components/ui";
import { t, type MessageKey } from "../../i18n";
import {
  DAYS,
  LOCAL_TYPES,
  type Condition,
  type FinderCourse,
  type Suggestion,
} from "../../lib/course-query";
import { errorText } from "../../lib/error-text";
import type { Finder } from "./use-finder";
import type { useFinderSelection } from "./use-finder-selection";

/** Core names the official filter groups in English; this table gives each
 * name its catalog key and leaves any other name as Core wrote it. */
const GROUP_NAMES: Record<string, MessageKey> = {
  "Course level": "courses.finder.group.level",
  "Day / delivery": "courses.finder.group.delivery",
  "Starting period": "courses.finder.group.start",
  "Course category": "courses.finder.group.category",
  "Requirement category": "courses.finder.group.requirement",
  "Teaching language": "courses.finder.group.language",
  "Official recommendations": "courses.finder.group.recommended",
  "Other official filters": "courses.finder.group.other",
};
const groupName = (name: string) =>
  GROUP_NAMES[name] ? t(GROUP_NAMES[name]) : name;

const TAG: Partial<Record<Condition["type"], MessageKey>> = {
  time: "courses.time",
  code: "courses.code",
  dept: "settings.main.department",
  level: "courses.level",
  format: "courses.format",
  lang: "common.language",
  kind: "courses.type",
  credits: "courses.credits",
};

/** What a condition is about, by its pill's colour; the rest take the accent. */
const TONE: Partial<Record<Condition["type"], "ok" | "warn" | "ink">> = {
  mark: "warn",
  group: "warn",
  quarter: "ink",
  text: "ink",
  free: "ok",
  format: "ok",
  lang: "ok",
  kind: "ok",
  dept: "ok",
  level: "ok",
  credits: "ok",
};

const conditionName = (c: Condition) =>
  c.type === "code" ||
  c.type === "time" ||
  c.type === "level" ||
  c.type === "dept"
    ? c.label
    : groupName(c.label);

/** "Not", or the kind of condition, before its name. */
const conditionTag = (c: Condition) => {
  if (c.exclude) return t("courses.not");
  const tag = TAG[c.type];
  return tag && t(tag);
};

/** How a schedule that is not a weekly slot reads. */
const SCHEDULE_KIND: Record<string, MessageKey> = {
  intensive: "courses.finder.scheduleIntensive",
  seminar: "courses.finder.scheduleSeminar",
  internship: "courses.finder.scheduleInternship",
  tba: "courses.finder.scheduleTba",
  "on-demand": "courses.finder.scheduleOnDemand",
};

// `DAYS` is the syllabus's own day notation (月火水…), a data format the
// finder query also parses, so weekly slots keep it in every language.
export const scheduleText = (course: FinderCourse) =>
  course.schedule
    .map((s) =>
      s.kind === "weekly" && s.day && s.periods
        ? `${DAYS[s.day - 1] ?? s.day}${s.periods[0]}-${s.periods[1]}`
        : SCHEDULE_KIND[s.kind]
          ? t(SCHEDULE_KIND[s.kind])
          : s.kind,
    )
    .join(" ") || "—";

/** `text`, marked where it holds what was searched for. */
export const Found = ({ text, query }: { text: string; query: string }) => (
  <Highlight
    component="span"
    inherit
    highlight={query}
    color="var(--warn-soft)"
    highlightStyles={{ color: "inherit" }}
  >
    {text}
  </Highlight>
);

function ConditionPill({
  condition,
  remove,
}: {
  condition: Condition;
  remove: () => void;
}) {
  const name = conditionName(condition);
  const tag = conditionTag(condition);
  const tone = condition.exclude
    ? "danger"
    : (TONE[condition.type] ?? "accent");
  return (
    <RemovablePill
      data-condition
      c={tone}
      style={{ background: `var(--mantine-color-${tone}-light)` }}
      ff={
        condition.type === "code" && !condition.exclude
          ? "monospace"
          : undefined
      }
      removeLabel={`${t("common.remove")} ${name}`}
      onRemove={remove}
    >
      {tag && (
        <Text component="span" size="xs" fw={500} opacity={0.75}>
          {tag}{" "}
        </Text>
      )}
      {name}
      {LOCAL_TYPES.has(condition.type) && !condition.exclude && (
        <Text
          component="span"
          fz="calc(var(--type-tick-size) * var(--text))"
          px="space1"
          bdrs="xs"
          opacity={0.8}
          style={{ background: "var(--surface)" }}
        >
          {t("courses.finder.local")}
        </Text>
      )}
    </RemovablePill>
  );
}

const count = (value: number) =>
  value >= 0 && (
    <Text
      component="span"
      size="xs"
      c={value ? "muted" : "danger"}
      style={{ fontVariantNumeric: "tabular-nums" }}
    >
      {value}
    </Text>
  );

/** What one suggestion says, and what stands at its end. */
function SuggestionText({
  suggestion: s,
  query,
  selection,
}: {
  suggestion: Suggestion;
  query: string;
  selection: ReturnType<typeof useFinderSelection>;
}) {
  switch (s.kind) {
    case "category":
      return (
        <>
          <span>{groupName(s.label)}</span>
          <ChevronRight size={12} color="var(--muted)" aria-hidden />
        </>
      );
    case "condition": {
      const tag = conditionTag(s.condition);
      return (
        <>
          <span>
            {tag && (
              <Text component="span" size="xs" fw={500} c="muted" me="space3">
                {tag}
              </Text>
            )}
            <Found text={conditionName(s.condition)} query={query} />
          </span>
          {count(s.count)}
        </>
      );
    }
    case "course": {
      const { course } = s.row;
      const chosen = selection.selected.has(course.id);
      return (
        <>
          {/* One the chosen filters leave out: still offered by name, below
              the ones that fit and quieter. */}
          <Text component="span" inherit c={s.outside ? "muted" : undefined}>
            {chosen && (
              <Check
                size={12}
                color="var(--ok)"
                style={{ marginInlineEnd: "var(--space-2)" }}
                aria-hidden
              />
            )}
            <Found text={course.title} query={query} />
            <Text component="span" size="xs" c="muted" ms="space3">
              <Found text={course.code} query={query} /> ·{" "}
              {scheduleText(course)} · {course.quarters.join(" ")}
            </Text>
          </Text>
          <Text component="span" size="xs" c="muted" flex="none">
            {selection.placed(s.row)
              ? t("courses.onTimetable")
              : chosen
                ? t("courses.selected")
                : s.outside
                  ? t("courses.finder.outsideFilters")
                  : t("courses.enterToSelect")}
          </Text>
        </>
      );
    }
    case "text": {
      const excluded = s.key.startsWith("!");
      return (
        <>
          <span>
            {excluded ? t("courses.not") : t("courses.searchFor")} “
            {query}”
          </span>
          {count(s.count)}
        </>
      );
    }
  }
}

const optionId = (index: number) => `course-finder-s${index}`;

/** The list under the field. It keeps one option chosen, and says which. */
function Suggestions({
  store,
  suggestions,
  onChosen,
  typed,
  ...text
}: {
  store: ComboboxStore;
  suggestions: readonly Suggestion[];
  /** The store has moved the choice. */
  onChosen: () => void;
  typed: boolean;
} & Omit<React.ComponentProps<typeof SuggestionText>, "suggestion">) {
  const choose = (index: number) => {
    store.selectOption(index);
    onChosen();
  };
  const chooseAgain = useEffectEvent(() =>
    choose(Math.max(0, store.getSelectedOptionIndex())),
  );
  // Here, not beside the field: the list is in the page only now, and a new
  // one keeps the place of the one it replaces.
  useEffect(() => chooseAgain(), [suggestions]);
  const headings: Record<Suggestion["kind"], string> = {
    category: t("courses.filterCategories"),
    condition: t(typed ? "courses.conditions" : "courses.common"),
    course: t("common.courses"),
    text: t("courses.search"),
  };
  // Neighbours of one kind under one heading; each option keeps its place in
  // the whole list, which the arrow keys walk.
  const groups: { kind: Suggestion["kind"]; items: [Suggestion, number][] }[] =
    [];
  suggestions.forEach((s, i) => {
    const last = groups.at(-1);
    if (last?.kind === s.kind) last.items.push([s, i]);
    else groups.push({ kind: s.kind, items: [[s, i]] });
  });
  return (
    <Combobox.Options mah={300} style={{ overflowY: "auto" }}>
      {groups.map(({ kind, items }) => (
        <Combobox.Group key={items[0][1]} label={headings[kind]}>
          {items.map(([s, i]) => (
            <Combobox.Option
              key={s.kind === "course" ? s.row.course.id : s.key}
              id={optionId(i)}
              value={String(i)}
              onMouseEnter={() => choose(i)}
            >
              <Group
                component="span"
                justify="space-between"
                gap="space5"
                wrap="nowrap"
              >
                <SuggestionText suggestion={s} {...text} />
              </Group>
            </Combobox.Option>
          ))}
        </Combobox.Group>
      ))}
    </Combobox.Options>
  );
}

const NONE: readonly Suggestion[] = [];

/**
 * The search field, in the way of a browser's address bar: type, pick a
 * suggestion, and conditions become pills. Same kind = or, different kinds =
 * and, "!" excludes.
 */
export function FinderSearch({
  finder,
  enabled,
  activate,
  quarter,
  selection,
}: {
  finder: Finder;
  enabled: boolean;
  activate: () => void;
  quarter: string;
  selection: ReturnType<typeof useFinderSelection>;
}) {
  const { input } = finder;
  const { chosen, addSelected } = selection;
  // A closed search keeps its conditions and shows none of them.
  const page = enabled ? finder.page : undefined;
  const suggestions = page?.suggestions ?? NONE;
  const [open, setOpen] = useState(false);
  const opened = open && suggestions.length > 0;
  /** The option the store is on, for `aria-activedescendant`: Mantine names it
   * only while it reads the keys itself. */
  const [option, setOption] = useState(0);
  const store = useCombobox({ opened, onOpenedChange: setOpen });
  const field = useRef<HTMLInputElement>(null);
  const composing = useRef(false);

  useHotkeys(
    [
      [
        "mod+K",
        (event) => {
          if (!field.current?.offsetParent) return;
          event.preventDefault();
          field.current.focus();
          field.current.select();
        },
        { preventDefault: false },
      ],
    ],
    [],
    true,
  );

  // Removed pills leave at once; committed ones show until Core answers.
  const factors = (page?.factors ?? [])
    .map((f) => f.alts.filter((c) => finder.keys.includes(c.key)))
    .filter((alts) => alts.length);
  const pending = finder.pending.filter(
    (key) =>
      enabled && !factors.some((alts) => alts.some((c) => c.key === key)),
  );

  const nameOption = () => setOption(store.getSelectedOptionIndex());
  const chooseFirst = () => {
    store.resetSelectedOption();
    store.selectFirstOption();
    nameOption();
  };
  const commit = (key: string) => {
    finder.commit(key);
    store.resetSelectedOption();
    setOpen(false);
  };
  const apply = (s: Suggestion | undefined) => {
    if (!s) return;
    if (s.kind === "category") {
      finder.type(s.key);
      chooseFirst();
      setOpen(true);
      field.current?.focus();
    } else if (s.kind === "course")
      selection.toggle(s.row); // keep the text: several matches can be picked in a row
    else commit(s.key);
  };

  // The store moves the choice; the keys are read here, since Enter and Tab
  // mean more than Mantine's own handling knows, and it runs after ours
  // whatever ours did.
  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    // Enter or Tab that confirms a composition is the IME's, not a commit.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const down = event.key === "ArrowDown";
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      addSelected();
    } else if (down || event.key === "ArrowUp") {
      event.preventDefault();
      if (!suggestions.length) return;
      if (opened) {
        if (down) store.selectNextOption();
        else store.selectPreviousOption();
        nameOption();
      } else {
        store.updateSelectedOptionIndex(down ? 0 : suggestions.length - 1);
        setOpen(true);
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (!input.trim() && chosen.length) addSelected();
      else if (opened) store.clickSelectedOption();
      else if (input.trim()) commit(input.trim());
    } else if (event.key === "Tab" && input.trim() && opened) {
      event.preventDefault();
      store.clickSelectedOption();
    } else if (event.key === "Escape") {
      setOpen(false);
    } else if (event.key === "Backspace" && !input && finder.keys.length) {
      finder.replace((current) => current.slice(0, -1));
    }
  };
  // While an IME composes, the text is shown but not searched; the
  // composition's end searches the field as it then reads, whichever order
  // the webview sends its input and composition events in.
  const onChange = (value: string, composingNow = false) => {
    activate();
    finder.type(value, !composing.current && !composingNow);
    chooseFirst();
    setOpen(true);
  };
  const onPaste = (event: React.ClipboardEvent<HTMLInputElement>) => {
    const text = event.clipboardData.getData("text");
    event.preventDefault();
    const { selectionStart, selectionEnd } = event.currentTarget;
    const pasted =
      input.slice(0, selectionStart ?? input.length) +
      text +
      input.slice(selectionEnd ?? input.length);
    activate();
    void finder
      .paste(text)
      .then((next) => {
        if (!next) return;
        if (!next.pasteHandled) {
          onChange(pasted);
          return;
        }
        selection.addPasted(next.pasted);
        const refused: [string, string[]][] = [
          [t("courses.notEligible"), next.ineligibleCodes],
          [
            t("courses.finder.notTaughtInQuarter", { quarter }),
            next.otherQuarterCodes,
          ],
          [t("courses.notFound"), next.missingCodes],
        ];
        selection.setError(
          refused
            .filter(([, codes]) => codes.length)
            .map(([reason, codes]) => `${reason}: ${codes.join(", ")}`)
            .join(" · "),
        );
      })
      .catch((reason) => selection.setError(errorText(reason)));
  };

  return (
    <Combobox
      store={store}
      keepMounted={false}
      onOptionSubmit={(index) => apply(suggestions[Number(index)])}
    >
      <Combobox.DropdownTarget>
        <PillsInput id="course-finder-input">
          <Pill.Group>
            {factors.map((alts) =>
              alts.map((c, i) => (
                <Group key={c.key} component="span" gap="space1" wrap="nowrap">
                  {i > 0 && (
                    <Text component="span" size="xs" c="muted">
                      /
                    </Text>
                  )}
                  <ConditionPill
                    condition={c}
                    remove={() =>
                      finder.replace((current) =>
                        current.filter((key) => key !== c.key),
                      )
                    }
                  />
                </Group>
              )),
            )}
            {/* Committed here, not yet read by Core. */}
            {pending.map((key) => (
              <Pill
                key={key}
                data-condition
                aria-busy
                c="accent"
                bd="1px solid var(--accent-soft)"
                opacity={0.7}
                style={{ background: "none" }}
              >
                {key}
              </Pill>
            ))}
            <Combobox.EventsTarget
              withKeyboardNavigation={false}
              withExpandedAttribute
              aria-activedescendant={opened ? optionId(option) : undefined}
            >
              <PillsInput.Field
                ref={field}
                value={input}
                aria-label={t("courses.findCourses")}
                title={t("courses.finder.pasteCodesHint")}
                spellCheck={false}
                // The pills on screen, not the keys: before the first search
                // the default keys have no pills yet and the box would be blank.
                placeholder={
                  factors.length || pending.length
                    ? ""
                    : t("courses.finder.searchBy")
                }
                onChange={(event) =>
                  onChange(
                    event.target.value,
                    (event.nativeEvent as InputEvent).isComposing,
                  )
                }
                onCompositionStart={() => {
                  composing.current = true;
                }}
                onCompositionEnd={(event) => {
                  composing.current = false;
                  onChange(event.currentTarget.value);
                }}
                onKeyDown={onKeyDown}
                onPaste={onPaste}
                onFocus={() => {
                  activate();
                  setOpen(true);
                }}
                onBlur={() => setOpen(false)}
              />
            </Combobox.EventsTarget>
          </Pill.Group>
        </PillsInput>
      </Combobox.DropdownTarget>
      <Combobox.Dropdown>
        <Suggestions
          store={store}
          suggestions={suggestions}
          onChosen={nameOption}
          typed={Boolean(input.trim())}
          // What was typed, marked where a suggestion holds it.
          query={input.replace(/^!/, "").trim()}
          selection={selection}
        />
        <Combobox.Footer>
          <Group gap="space6" c="muted">
            {(
              [
                ["↑↓", "courses.finder.hintChoose"],
                ["↵", "courses.finder.hintApply"],
                ["Tab", "courses.finder.hintComplete"],
                ["!", "courses.finder.hintExclude"],
              ] as const
            ).map(([key, hint]) => (
              <Text component="span" size="xs" key={key}>
                <Kbd size="xs">{key}</Kbd> {t(hint)}
              </Text>
            ))}
          </Group>
        </Combobox.Footer>
      </Combobox.Dropdown>
    </Combobox>
  );
}
