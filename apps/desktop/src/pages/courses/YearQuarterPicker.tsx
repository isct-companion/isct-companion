import { Box, Collapse, Group, Text, Toolbar } from "@mantine/core";
import { ChevronRight, Plus } from "lucide-react";
import { Fragment, useEffect, useId, useRef, useState } from "react";
import type { TermId } from "../../lib/model";
import { t } from "../../i18n";
import { IconButton } from "../../components/ui";
import { baseDuration } from "../../generated/design/motion";
import styles from "./courses.module.scss";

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
  onAdd,
}: {
  terms: TermId[];
  selected: TermId;
  current: TermId;
  onSelect: (term: TermId) => void;
  onAdd?: () => void;
}) {
  const years = [...new Set(terms.map((term) => term.split("-")[0]))].sort();
  const [expanded, setExpanded] = useState(current.split("-")[0]);
  const previous = useRef(selected);
  const id = useId();
  useEffect(() => {
    if (selected !== previous.current) setExpanded(selected.split("-")[0]);
    previous.current = selected;
  }, [selected]);
  return (
    <Toolbar
      withBorder={false}
      variant="light"
      loop={false}
      miw={0}
      classNames={{ root: styles.quarterPicker, toggle: styles.quarterToggle }}
      aria-label={t("common.quarter")}
    >
      {years.map((year) => {
        const open = expanded === year;
        const shown = selected.startsWith(`${year}-`);
        return (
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
              onKeyDown={(event: React.KeyboardEvent) => {
                // Right enters an open year; on a closed one it opens it.
                if (
                  open ||
                  (event.key !== "ArrowRight" && event.key !== "ArrowDown")
                )
                  return;
                event.preventDefault();
                event.stopPropagation();
                setExpanded(year);
              }}
            >
              {year}
              {shown && !open && (
                <Text
                  component="span"
                  fz="calc(var(--type-tick-size) * var(--text))"
                  c="accent"
                >
                  {selected.split("-")[1]}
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
                  aria-label={`${year} · ${t("common.quarter")}`}
                  value={selected}
                  // Pressing the quarter shown keeps it: one is always shown.
                  onChange={(term) => onSelect((term as TermId) ?? selected)}
                >
                  {terms
                    .filter((term) => term.startsWith(`${year}-`))
                    .map((term, index) => (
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
                          aria-label={term.replace("-", " ")}
                        >
                          {term.split("-")[1]}
                          {term === current && (
                            <Box
                              component="i"
                              w={5}
                              h={5}
                              bdrs="xl"
                              bg="accent"
                              title={t("courses.currentQuarter")}
                            />
                          )}
                        </Toolbar.ToggleItem>
                      </Fragment>
                    ))}
                </Toolbar.ToggleGroup>
              </Group>
            </Collapse>
          </Group>
        );
      })}
      {onAdd && (
        <IconButton
          size={30}
          bd="1px dashed var(--line)"
          label={t("courses.addQuarter")}
          onClick={onAdd}
        >
          <Plus size={14} aria-hidden />
        </IconButton>
      )}
    </Toolbar>
  );
}
