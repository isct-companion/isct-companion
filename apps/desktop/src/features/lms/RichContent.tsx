import {
  memo,
  useEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import type {
  ReaderBlock,
  ReaderDoc,
  LineStyle,
  TextLine,
  RichFile,
  RichSpan,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { extension, fileFamily } from "../../lib/file-types";
import { LmsIcon } from "./LmsIcon";
import { onSignedIn, thumbnailUrl } from "./thumbnails";

/** The course whose files a page's pictures come from. */
export type FileAccess = { courseId: string };

/**
 * Links that are folders in the outline (a ZIP): `of` names the folder a
 * link's address is, `render` draws it. Such a link shows as that folder.
 */
export type LinkedFolders = {
  of: (url: string) => string | undefined;
  render: (url: string, title: string) => ReactNode;
};

type OpenLink = (url: string, title: string, anchor?: Element) => void;

export const ImageThumbnail = memo(function ImageThumbnail({
  url,
  files,
}: {
  url: string;
  files: FileAccess;
}) {
  const element = useRef<HTMLSpanElement>(null);
  const [src, setSrc] = useState<string | undefined>(() =>
    thumbnailUrl(files.courseId, url),
  );
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(
    () =>
      onSignedIn(() => {
        setFailed(false);
        setAttempt((value) => value + 1);
      }),
    [],
  );
  useEffect(() => {
    if (src || failed) return;
    let disposed = false;
    const load = () => {
      if (!disposed) setSrc(thumbnailUrl(files.courseId, url));
    };
    const observer =
      typeof IntersectionObserver === "undefined"
        ? undefined
        : new IntersectionObserver(
            (entries) => {
              if (entries.some((entry) => entry.isIntersecting)) {
                observer!.disconnect();
                load();
              }
            },
            { rootMargin: "200px" },
          );
    if (observer && element.current) observer.observe(element.current);
    else load();
    return () => {
      disposed = true;
      observer?.disconnect();
    };
  }, [url, src, failed, attempt, files]);
  return (
    <span
      ref={element}
      className={`lmsFileTile lmsThumbnail${loaded ? " loaded" : ""}`}
      data-family="image"
      aria-hidden="true"
    >
      <LmsIcon name="image" size={18} />
      {src && (
        <img
          src={src}
          alt=""
          decoding="async"
          onLoad={() => setLoaded(true)}
          onError={() => {
            setSrc(undefined);
            setLoaded(false);
            setFailed(true);
          }}
        />
      )}
    </span>
  );
});

type Context = {
  files: FileAccess;
  openLink: OpenLink;
  folders?: LinkedFolders;
};

function opener(context: Context, url: string, title: string) {
  return (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    context.openLink(url, title, event.currentTarget);
  };
}

/** A picture or picture file: its thumbnail and caption. A click opens
 * `target`, the link around the picture, or else the picture. */
function ImageCard({
  url,
  target = url,
  caption,
  context,
}: {
  url: string;
  target?: string;
  caption: string;
  context: Context;
}) {
  return (
    <a
      href={target}
      className="lmsAttachmentCard lmsImageCard"
      onClick={opener(context, target, caption)}
    >
      <ImageThumbnail url={url} files={context.files} />
      <span className="lmsImageCaption">{caption}</span>
    </a>
  );
}

/** An LMS file: a card with its type tile, name and meta line (type · note). */
function FileCard({
  url,
  name,
  note,
  context,
}: {
  url: string;
  name: string;
  note?: string | null;
  context: Context;
}) {
  const folder = context.folders?.of(url);
  if (folder)
    return (
      <div className="lmsLinkedFolder">
        {context.folders!.render(folder, name)}
      </div>
    );
  if (fileFamily(url) === "image")
    return <ImageCard url={url} caption={name} context={context} />;
  const type = extension(url).toUpperCase() || "FILE";
  return (
    <a
      href={url}
      className="lmsAttachmentCard"
      data-family={fileFamily(url)}
      onClick={opener(context, url, name)}
    >
      <span className="lmsAttachmentName">{name}</span>
      <small>{note ? `${type} · ${note}` : type}</small>
    </a>
  );
}

function styled(span: RichSpan, text: ReactNode) {
  let node = text;
  if (span.code) node = <code>{node}</code>;
  if (span.strike) node = <s>{node}</s>;
  if (span.underline) node = <u>{node}</u>;
  if (span.italic) node = <i>{node}</i>;
  if (span.bold) node = <b>{node}</b>;
  return node;
}

function Spans({ spans, context }: { spans: RichSpan[]; context: Context }) {
  return spans.map((span, index) => {
    const link = span.link;
    if (span.image)
      return (
        <ImageCard
          key={index}
          url={span.image}
          target={link?.url}
          caption={span.text || t("lms.image")}
          context={context}
        />
      );
    if (!link) return <span key={index}>{styled(span, span.text)}</span>;
    if (link.kind === "file")
      return (
        <FileCard
          key={index}
          url={link.url}
          name={span.text.trim() || link.url.split("/").pop() || t("lms.file")}
          context={context}
        />
      );
    const folder = context.folders?.of(link.url);
    if (folder)
      return (
        <div className="lmsLinkedFolder" key={index}>
          {context.folders!.render(folder, span.text || folder)}
        </div>
      );
    return (
      <a
        key={index}
        href={link.url}
        onClick={opener(context, link.url, span.text || t("lms.link"))}
      >
        {styled(span, span.text)}
      </a>
    );
  });
}

/** Whether a run of text holds a block of its own (a folder), so its
 * paragraph cannot be a `<p>`. */
function holdsBlock(spans: RichSpan[], context: Context) {
  return spans.some(
    (span) =>
      !span.image &&
      span.link &&
      context.folders?.of(span.link.url) !== undefined,
  );
}

type ListItem = Extract<LineStyle, { kind: "listItem" }> &
  Pick<TextLine, "spans">;

/** Consecutive list items as nested lists, by their depth. */
function List({ items, context }: { items: ListItem[]; context: Context }) {
  const base = Math.min(...items.map((item) => item.depth));
  const entries: { item?: ListItem; nested: ListItem[] }[] = [];
  for (const item of items) {
    if (item.depth === base) entries.push({ item, nested: [] });
    else if (entries.length) entries.at(-1)!.nested.push(item);
    else entries.push({ nested: [item] });
  }
  const first = entries.find((entry) => entry.item)?.item;
  const children = entries.map((entry, index) => (
    <li key={index} value={entry.item?.number ?? undefined}>
      {entry.item && <Spans spans={entry.item.spans} context={context} />}
      {entry.nested.length > 0 && (
        <List items={entry.nested} context={context} />
      )}
    </li>
  ));
  return first?.number != null ? <ol>{children}</ol> : <ul>{children}</ul>;
}

function Files({ files, context }: { files: RichFile[]; context: Context }) {
  return (
    <div className="lmsFileList">
      {files.map((file) => (
        <FileCard
          key={file.url}
          url={file.url}
          name={file.name || t("lms.file")}
          note={file.note}
          context={context}
        />
      ))}
    </div>
  );
}

type DisplayBlock =
  | Exclude<ReaderBlock, { kind: "text" }>
  | (Exclude<LineStyle, { kind: "listItem" }> & Pick<TextLine, "spans">);
function Block({ block, context }: { block: DisplayBlock; context: Context }) {
  switch (block.kind) {
    case "paragraph": {
      const spans = <Spans spans={block.spans} context={context} />;
      return holdsBlock(block.spans, context) ? (
        <div>{spans}</div>
      ) : (
        <p>{spans}</p>
      );
    }
    case "heading": {
      const Heading =
        (["h2", "h3", "h4", "h5"] as const)[block.level - 1] ?? "h5";
      return (
        <Heading>
          <Spans spans={block.spans} context={context} />
        </Heading>
      );
    }
    case "quote":
      return (
        <blockquote>
          <Spans spans={block.spans} context={context} />
        </blockquote>
      );
    case "code":
      return <pre>{block.spans.map((s) => s.text).join("")}</pre>;
    case "rule":
      return <hr />;
    case "table":
      return (
        <table>
          <tbody>
            {block.rows.map((row, index) => (
              <tr
                key={index}
                className={
                  row.mark
                    ? `lmsRow${row.mark[0].toUpperCase()}${row.mark.slice(1)}`
                    : undefined
                }
              >
                {row.cells.map((cell, index) => {
                  const Cell = cell.header ? "th" : "td";
                  return (
                    <Cell
                      key={index}
                      colSpan={cell.colspan}
                      rowSpan={cell.rowspan}
                    >
                      <Spans spans={cell.spans} context={context} />
                    </Cell>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      );
    case "files":
      return <Files files={block.files} context={context} />;
  }
}

/** Render the text blocks of a document or announcement. */
export const RichContent = memo(function RichContent({
  doc,
  openLink,
  files,
  folders,
}: {
  files: FileAccess;
  doc: Pick<ReaderDoc, "blocks">;
  openLink: OpenLink;
  folders?: LinkedFolders;
}) {
  const context: Context = { files, openLink, folders };
  return (
    <div className="lmsRichContent">
      {doc.blocks.map((block, i) =>
        block.kind === "text" ? (
          <TextRun key={i} lines={block.lines} context={context} />
        ) : (
          <Block key={i} block={block} context={context} />
        ),
      )}
    </div>
  );
});

/** HTML lists need a list element around consecutive items. */
function TextRun({ lines, context }: { lines: TextLine[]; context: Context }) {
  const out: ReactNode[] = [];
  let items: ListItem[] = [];
  function closeList() {
    if (items.length)
      out.push(<List key={out.length} items={items} context={context} />);
    items = [];
  }
  for (const { style, spans } of lines) {
    if (style.kind === "listItem") {
      items.push({ ...style, spans });
    } else {
      closeList();
      out.push(
        <Block
          key={out.length}
          block={{ ...style, spans }}
          context={context}
        />,
      );
    }
  }
  closeList();
  return out;
}
