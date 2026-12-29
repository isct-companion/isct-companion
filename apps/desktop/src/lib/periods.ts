import { t } from "@app/i18n";

/** `3–4限`, `Periods 3–4`: Core's teaching-period pair in the UI language. */
export function periodsLabel(
  periods: readonly [number, number] | null | undefined,
): string | undefined {
  if (!periods) return undefined;
  const [first, last] = periods;
  return t("format.periodsRange", {
    range: first === last ? `${first}` : `${first}–${last}`,
  });
}
