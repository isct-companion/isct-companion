/** The fields of `edited` that differ from `shown`, what a form saves: Core
 * writes those and leaves the rest as stored. Everything for a new record. */
export function changedFields<T extends object>(
  shown: T | undefined,
  edited: T,
): Partial<T> {
  if (!shown) return edited;
  return Object.fromEntries(
    Object.entries(edited).filter(
      ([key, value]) =>
        JSON.stringify(value) !== JSON.stringify(shown[key as keyof T]),
    ),
  ) as Partial<T>;
}
