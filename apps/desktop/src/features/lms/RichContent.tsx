import { createContext, memo, use, useMemo, type ReactNode } from "react";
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
import { FileTile } from "./LmsIcon";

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
const linksIn = (node: DOMNode): Element[] =>
  !(node instanceof Element)
    ? []
    : node.name === "a"
      ? [node]
      : children(node).flatMap(linksIn);

/** The address of a link Core marked as an LMS file (`lms_html`). */
const fileOf = (link: Element) =>
  link.attribs.class === "lmsFile" ? safeUrl(link.attribs.href) : undefined;

/** A link in teacher HTML: an LMS file as a card or a ZIP's folder row, or
 * the link as written. */
function ContentLink({ node }: { node: Element }) {
  const { openLink, folders } = use(Reading)!;
  const url = safeUrl(node.attribs.href);
  const text = textOf(node);
  const file = fileOf(node);
  const title = file
    ? text.trim() || file.split("/").pop() || t("lms.file")
    : text;
  const folder = url && folders?.of(url, !!file);
  if (folder)
    return (
      // Keyed so another ZIP in the same place starts closed, not downloading.
      <div key={folder} className="lmsLinkedFolder">
        {folders!.render(folder, title || folder)}
      </div>
    );
  return (
    <a
      {...attributesToProps(node.attribs)}
      {...(file && { className: "lmsAttachmentCard" })}
      onClick={(event) => {
        event.preventDefault();
        if (url) openLink(url, title || t("lms.link"), event.currentTarget);
      }}
    >
      {file ? (
        <>
          <FileTile family={fileFamily(file)} />
          <span className="lmsAttachmentName">{title}</span>
          <small>{extension(file).toUpperCase() || "FILE"}</small>
        </>
      ) : (
        domToReact(children(node), { replace })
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
    const [link, ...others] = linksIn(item);
    if (item.name !== "li" || !link || others.length) return;
    if (!fileOf(link)) return;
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
