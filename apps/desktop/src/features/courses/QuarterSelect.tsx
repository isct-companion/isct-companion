import { t } from "../../i18n";
import { Select } from "@mantine/core";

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
      wrapperProps={{ "data-quarter-select": true }}
      flex="none"
      pl="space5"
      styles={{ input: { fontVariantNumeric: "tabular-nums" } }}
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
