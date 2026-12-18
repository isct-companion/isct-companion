import table from "../../../config/review-tags.json";

/** The tag table the app's form, the course page and the model share. */
interface Row {
  id: string;
  select: string;
  form: boolean;
}
interface Tag {
  id: string;
  row: string;
  rule?: string;
}

const rows = new Map<string, Row>(table.rows.map((row) => [row.id, row]));
const tags = new Map<string, Tag>(table.tags.map((tag) => [tag.id, tag]));

const rowOf = (tag: string): Row | undefined =>
  rows.get(tags.get(tag)?.row ?? "");

/** Whether an author can have chosen exactly these: known, offered by the
 * form, none twice and one at most where the form takes one. */
export function choosable(chosen: string[]): boolean {
  const single = new Set<string>();
  return (
    new Set(chosen).size === chosen.length &&
    chosen.every((tag) => {
      const row = rowOf(tag);
      if (!row?.form) return false;
      if (row.select !== "one") return true;
      if (single.has(row.id)) return false;
      single.add(row.id);
      return true;
    })
  );
}

/** What the model may add: tags with a rule, leaving out every question the
 * author answered and every tag the author took back. */
export function addable(chosen: string[], dropped: string[]): Tag[] {
  const answered = new Set(
    chosen.map(rowOf).flatMap((row) => (row?.select === "one" ? [row.id] : [])),
  );
  return [...tags.values()].filter(
    (tag) =>
      tag.rule &&
      !answered.has(tag.row) &&
      !chosen.includes(tag.id) &&
      !dropped.includes(tag.id),
  );
}
