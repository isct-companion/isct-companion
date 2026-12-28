import { t } from "../../i18n";
import { Select } from "@mantine/core";
import styles from "./quarter-select.module.scss";

/** A list's quarter, grouped by year; `all` adds every quarter together. */
export function QuarterSelect({
  value,
  terms,
  all = false,
  onChange,
}: {
  value: string;
  terms: readonly string[];
  all?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Select
      className={styles.lectureTerm}
      variant="unstyled"
      fw={600}
      aria-label={t("common.quarter")}
      value={value}
      onChange={(value) => value !== null && onChange(value)}
      data={[
        ...(all ? [{ value: "all", label: t("lectures.allQuarters") }] : []),
        ...[...new Set(terms.map((item) => item.slice(0, 4)))].map((year) => ({
          group: year,
          items: terms
            .filter((item) => item.startsWith(`${year}-`))
            .map((item) => ({ value: item, label: item.replace("-", " ") })),
        })),
      ]}
    />
  );
}
