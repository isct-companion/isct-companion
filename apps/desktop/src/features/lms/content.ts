import type { RichBlock, RichDoc } from "../../generated/persistence";

export function safeUrl(raw?: string | null): string | undefined {
  try {
    const url = new URL(raw ?? "");
    return url.protocol === "https:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}

/** The words of a document Core read, for the outline's search. */
export function docText(doc?: RichDoc): string {
  if (!doc) return "";
  return doc.blocks
    .map((block) => {
      switch (block.kind) {
        case "paragraph":
        case "heading":
        case "listItem":
        case "quote":
          return block.spans.map((span) => span.text).join("");
        case "code":
          return block.text;
        case "table":
          return block.rows
            .flatMap((row) => row.cells)
            .map((cell) => cell.spans.map((span) => span.text).join(""))
            .join(" ");
        case "files":
          return block.files.map((file) => file.name).join(" ");
        case "announcement":
          return block.title;
        case "rule":
          return "";
      }
    })
    .join(" ");
}

export type Announcement = Extract<RichBlock, { kind: "announcement" }> & {
  /** The post's own text: the blocks up to the next post. */
  doc: RichDoc;
};

/** A forum's posts, each headed by the announcement block Core starts it with. */
export function posts(doc?: RichDoc): Announcement[] {
  const found: Announcement[] = [];
  for (const block of doc?.blocks ?? []) {
    if (block.kind === "announcement")
      found.push({ ...block, doc: { blocks: [] } });
    else found.at(-1)?.doc.blocks.push(block);
  }
  return found;
}
