import { ChevronRight, Plus } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import type { TermId } from "../../lib/model";
import { t } from "../../i18n";
import styles from "./courses.module.scss";
import { UnstyledButton, Group } from "@mantine/core";
import { IconButton } from "../../components/ui";
import clsx from "clsx";

/** One expanded year. Clicking a year opens its quarters (hover does not,
 * so the toolbar never shifts under a passing pointer); opening a year
 * changes navigation, never the displayed schedule. */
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
    <Group
      gap="space4"
      className={styles.yearQuarterPicker}
      aria-label={t("common.quarter")}
    >
      {years.map((year) => {
        const open = expanded === year;
        const selectedYear = selected.startsWith(`${year}-`);
        const groupTerms = terms.filter((term) => term.startsWith(`${year}-`));
        return (
          <div
            key={year}
            className={clsx(
              styles.yearQuarterGroup,
              open && styles.expanded,
              selectedYear && styles.selectedYear,
            )}
          >
            <UnstyledButton
              className={styles.yearQuarterYear}
              aria-expanded={open}
              aria-controls={`${id}-${year}`}
              onClick={() => setExpanded(year)}
              onKeyDown={(event) => {
                if (event.key === "ArrowRight" || event.key === "ArrowDown") {
                  event.preventDefault();
                  setExpanded(year);
                }
              }}
            >
              <span>{year}</span>
              {selectedYear && !open && <small>{selected.split("-")[1]}</small>}
              {!open && (
                <ChevronRight
                  className={styles.yearQuarterChevron}
                  size={12}
                  strokeWidth={1.75}
                  aria-hidden
                />
              )}
            </UnstyledButton>
            <div
              className={styles.yearQuarterDrawer}
              id={`${id}-${year}`}
              aria-hidden={!open}
              inert={!open}
            >
              <div className={styles.yearQuarterDrawerInner}>
                <span
                  className={styles.yearQuarterDivider}
                  aria-hidden="true"
                />
                <Group
                  gap={0}
                  wrap="nowrap"
                  py="space2"
                  px="space3"
                  role="tablist"
                  aria-label={`${year} · ${t("common.quarter")}`}
                >
                  {groupTerms.map((term, index) => (
                    <span className={styles.yearQuarterStep} key={term}>
                      {index > 0 && (
                        <span
                          className={styles.yearQuarterSeparator}
                          aria-hidden
                        >
                          ·
                        </span>
                      )}
                      <UnstyledButton
                        role="tab"
                        aria-label={term.replace("-", " ")}
                        aria-selected={term === selected}
                        className={clsx(
                          styles.yearQuarterChoice,
                          term === selected && styles.active,
                        )}
                        onClick={() => onSelect(term)}
                      >
                        {term.split("-")[1]}
                        {term === current && (
                          <i title={t("courses.currentQuarter")} />
                        )}
                      </UnstyledButton>
                    </span>
                  ))}
                </Group>
              </div>
            </div>
          </div>
        );
      })}
      {onAdd && (
        <IconButton
          className={styles.yearQuarterAdd}
          label={t("courses.addQuarter")}
          onClick={onAdd}
        >
          <Plus size={14} strokeWidth={1.75} aria-hidden />
        </IconButton>
      )}
    </Group>
  );
}
