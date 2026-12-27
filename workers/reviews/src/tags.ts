import table from "../../../config/review-tags.json";

/** The tag table the app's form, the course page and the model share. */
interface Row {
  id: string;
  select: string;
  form: boolean;
  /** Asked only once one of these is chosen. */
  needs?: string[];
  /** Not asked once one of these is chosen. */
  unless?: string[];
}
export interface Tag {
  id: string;
  row: string;
  rule?: string;
  form?: boolean;
}

const rows = new Map<string, Row>(table.rows.map((row) => [row.id, row]));
const tags = new Map<string, Tag>(table.tags.map((tag) => [tag.id, tag]));

const rowOf = (tag: string): Row | undefined =>
  rows.get(tags.get(tag)?.row ?? "");

const asked = (row: Row, chosen: string[]): boolean =>
  row.form &&
  (!row.needs || row.needs.some((tag) => chosen.includes(tag))) &&
  !row.unless?.some((tag) => chosen.includes(tag));

/** Whether an author can have chosen exactly these: offered by the form
 * beside the others, none twice and one at most where it takes one. */
export function choosable(chosen: string[]): boolean {
  const single = new Set<string>();
  return (
    new Set(chosen).size === chosen.length &&
    chosen.every((tag) => {
      const row = rowOf(tag);
      if (!row || !asked(row, chosen) || tags.get(tag)?.form === false) return false;
      if (row.select !== "one") return true;
      if (single.has(row.id)) return false;
      single.add(row.id);
      return true;
    })
  );
}

/** What stays of `chosen` once `tag` is taken off: nothing it was asked for. */
export function without(chosen: string[], tag: string): string[] {
  const left = chosen.filter((other) => other !== tag);
  const orphan = left.find((other) => {
    const row = rowOf(other);
    return row !== undefined && !asked(row, left);
  });
  return orphan === undefined ? left : without(left, orphan);
}

/** The tags with what each says, as the model reads them. */
export const described = (chosen: string[]): Tag[] =>
  chosen.flatMap((id) => tags.get(id) ?? []);

/** Which of the model's `added` tags count beside its author's: none of a
 * question the author answered, and none `dropped` from the review. */
export function counted(
  added: string[],
  chosen: string[],
  dropped: string[],
): string[] {
  const answered = new Set(
    chosen.map(rowOf).flatMap((row) => (row?.select === "one" ? [row.id] : [])),
  );
  return added.filter(
    (tag) =>
      !answered.has(tags.get(tag)?.row ?? "") &&
      !chosen.includes(tag) &&
      !dropped.includes(tag),
  );
}

/** What the model may add: tags with a rule that would count. */
export function addable(chosen: string[], dropped: string[]): Tag[] {
  const ruled = [...tags.values()]
    .filter((tag) => tag.rule)
    .map((tag) => tag.id);
  return described(counted(ruled, chosen, dropped));
}
