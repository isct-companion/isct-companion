import {
  createContext,
  memo,
  use,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import parse, {
  attributesToProps,
  domToReact,
  Element,
  Text,
  type DOMNode,
} from "html-react-parser";
import { t } from "../../i18n";
import { extension, fileFamily } from "../../lib/file-types";
import { safeUrl } from "./content";
import { lmsFileUrl } from "./files";
import { FileTile } from "./LmsIcon";
import { onSignedIn } from "./signed-in";

/**
 * Links that are folders in the outline (a ZIP): `of` names the folder a
 * link's address is (`lmsFile`: Core marked it as an LMS file), `render`
 * draws it. Such a link's card is replaced in place by that folder.
 */
export type LinkedFolders = {
  of: (url: string, lmsFile: boolean) => string | undefined;
  render: (url: string, title: string) => ReactNode;
};

const Reading = createContext<{
  /** The course whose folder keeps the text's pictures. */
  courseId: string;
  openLink: (url: string, title: string, anchor?: globalThis.Element) => void;
  folders?: LinkedFolders;
} | null>(null);

const children = (node: Element) => node.children as DOMNode[];
const textOf = (node: DOMNode): string =>
  node instanceof Text
    ? node.data
    : node instanceof Element
      ? children(node).map(textOf).join("")
      : "";
const within = (node: DOMNode, name: string): Element[] =>
  !(node instanceof Element)
    ? []
    : node.name === name
      ? [node]
      : children(node).flatMap((child) => within(child, name));

/** The address of a link Core marked as an LMS file (`lms_html`). */
const fileOf = (link: Element) =>
  link.attribs.class === "lmsFile" ? safeUrl(link.attribs.href) : undefined;

/** A picture in the text: as wide as the text has room for, never enlarged.
 * Core's file scheme answers it from the course folder or downloads it. */
function Picture({ node, onLost }: { node: Element; onLost: () => void }) {
  const { courseId } = use(Reading)!;
  const { src, ...shown } = attributesToProps(node.attribs);
  const [natural, setNatural] = useState<number>();
  return (
    <img
      {...shown}
      className="lmsPicture"
      data-loading={natural === undefined || undefined}
      style={natural ? { maxWidth: `min(100%, ${natural}px)` } : undefined}
      loading="lazy"
      decoding="async"
      src={lmsFileUrl(String(src), courseId)}
      onLoad={(event) => setNatural(event.currentTarget.naturalWidth)}
      onError={onLost}
    />
  );
}

/** A link in teacher HTML: the pictures in it, an LMS file as a card or a
 * ZIP's folder row, or the link as written. A picture that cannot be loaded
 * leaves the file's card, until the LMS account signs in again. */
function ContentLink({ node }: { node: Element }) {
  const { openLink, folders } = use(Reading)!;
  const [lost, setLost] = useState(false);
  useEffect(
    () => (lost ? onSignedIn(() => setLost(false)) : undefined),
    [lost],
  );
  const url = safeUrl(node.attribs.href);
  const pictures = within(node, "img");
  const text =
    textOf(node).trim() ||
    pictures.map((picture) => picture.attribs.alt).join(" ");
  const file = fileOf(node);
  const title = file ? text || file.split("/").pop() || t("lms.file") : text;
  const folder = url && folders?.of(url, !!file);
  if (folder)
    return (
      // Keyed so another ZIP in the same place starts closed, not downloading.
      <div key={folder} className="lmsLinkedFolder">
        {folders!.render(folder, title || folder)}
      </div>
    );
  const card = file && (lost || !pictures.length);
  return (
    <a
      {...attributesToProps(node.attribs)}
      {...(file && { className: card ? "lmsAttachmentCard" : undefined })}
      onClick={(event) => {
        event.preventDefault();
        if (url) openLink(url, title || t("lms.link"), event.currentTarget);
      }}
    >
      {card ? (
        <>
          <FileTile family={fileFamily(file)} />
          <span className="lmsAttachmentName">{title}</span>
          <small>{extension(file).toUpperCase() || "FILE"}</small>
        </>
      ) : lost ? (
        text
      ) : (
        domToReact(children(node), {
          replace: (inner) =>
            inner instanceof Element && inner.name === "img" ? (
              <Picture node={inner} onLost={() => setLost(true)} />
            ) : (
              replace(inner)
            ),
        })
      )}
    </a>
  );
}

/**
 * The links of a list of nothing but files, which becomes a card grid. Any
 * other word in it is the teacher's, so that list stays as written with its
 * links as cards.
 */
function fileLinks(list: Element) {
  const links = [];
  for (const item of children(list)) {
    if (!(item instanceof Element)) continue;
    const [link, ...others] = within(item, "a");
    if (item.name !== "li" || !link || others.length) return;
    if (!fileOf(link) || within(link, "img").length) return;
    if (textOf(item).trim() !== textOf(link).trim()) return;
    links.push(link);
  }
  return links.length ? links : undefined;
}

/** Teacher HTML as the desktop lays it out. Core has already made it safe
 * (`schedule::lms_html`); links are checked again when one is opened. */
function replace(node: DOMNode) {
  if (!(node instanceof Element)) return;
  if (node.name === "a") return <ContentLink node={node} />;
  const links = /^[uo]l$/.test(node.name) && fileLinks(node);
  if (links)
    return (
      <div className="lmsFileList">
        {links.map((link, index) => (
          <ContentLink key={index} node={link} />
        ))}
      </div>
    );
}

export const RichContent = memo(function RichContent({
  html,
  ...reading
}: {
  html: string;
  courseId: string;
  openLink: (url: string, title: string, anchor?: globalThis.Element) => void;
  folders?: LinkedFolders;
}) {
  const content = useMemo(() => parse(html, { replace }), [html]);
  return (
    <Reading value={reading}>
      <div className="lmsRichContent">{content}</div>
    </Reading>
  );
});
