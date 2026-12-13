import {
  createContext,
  memo,
  use,
  useEffect,
  useMemo,
  useRef,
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
import { extension, fileFamily, previewKind } from "../../lib/file-types";
import { safeUrl } from "./content";
import { FileTile, LmsIcon } from "./LmsIcon";
import { onSignedIn, thumbnailUrl } from "./thumbnails";

/** The course whose files a page's pictures come from. */
export type FileAccess = { courseId: string };

/**
 * Links that are folders in the outline (a ZIP): `of` names the folder a
 * link's address is, `render` draws it. Such a link's card is replaced in
 * place by that folder.
 */
export type LinkedFolders = {
  of: (url: string) => string | undefined;
  render: (url: string, title: string) => ReactNode;
};

/**
 * A school picture, loaded at once or when it nears the view, and again once
 * a sign-in has finished after it failed.
 */
function usePicture(
  courseId: string,
  url: string,
  margin: string,
  eager = false,
) {
  const element = useRef<HTMLSpanElement>(null);
  const [state, setState] = useState<
    "waiting" | "loading" | "ready" | "unavailable"
  >(eager ? "loading" : "waiting");
  useEffect(
    () =>
      onSignedIn(() =>
        setState((now) => (now === "unavailable" ? "waiting" : now)),
      ),
    [],
  );
  useEffect(() => {
    if (state !== "waiting") return;
    if (typeof IntersectionObserver === "undefined") return setState("loading");
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setState("loading");
      },
      { rootMargin: margin },
    );
    observer.observe(element.current!);
    return () => observer.disconnect();
  }, [state, margin]);
  const image = (state === "loading" || state === "ready") && {
    src: thumbnailUrl(courseId, url),
    decoding: "async" as const,
    onLoad: () => setState("ready"),
    onError: () => setState("unavailable"),
  };
  return { element, state, image };
}

export const ImageThumbnail = memo(function ImageThumbnail({
  url,
  files,
}: {
  url: string;
  files: FileAccess;
}) {
  const { element, state, image } = usePicture(
    files.courseId,
    url,
    "200px",
    true,
  );
  return (
    <span
      ref={element}
      className={`lmsFileTile lmsThumbnail${state === "ready" ? " loaded" : ""}`}
      data-family="image"
      aria-hidden="true"
    >
      <LmsIcon name="image" size={18} />
      {image && <img alt="" {...image} />}
    </span>
  );
});

function InlineImage({
  url,
  alt,
  files,
}: {
  url: string;
  alt: string;
  files: FileAccess;
}) {
  const { element, state, image } = usePicture(files.courseId, url, "80px");
  return (
    <>
      <span ref={element} className="lmsInlineImage" data-state={state}>
        {image && <img alt={alt} className="lmsInlineThumbnail" {...image} />}
        {state === "unavailable" && <LmsIcon name="image" size={20} />}
      </span>
      <span className="lmsImageCaption">{alt}</span>
    </>
  );
}

const Reading = createContext<{
  openLink: (url: string, title: string, anchor?: globalThis.Element) => void;
  files: FileAccess;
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

const isAttachment = (url?: string) =>
  !!url &&
  previewKind(url) !== "image" &&
  new URL(url).pathname.includes("/pluginfile.php/");

/** A link in teacher HTML: a picture, a file's card, a ZIP's folder row, or
 * the link as written. `uploaded` joins a card's meta line. */
function ContentLink({ node, uploaded }: { node: Element; uploaded?: string }) {
  const { openLink, files, folders } = use(Reading)!;
  const url = safeUrl(node.attribs.href);
  const text = textOf(node);
  const image = url && previewKind(url) === "image";
  const file = isAttachment(url);
  const title = image
    ? text.trim() || t("lms.image")
    : file
      ? text.trim() || url!.split("/").pop() || t("lms.file")
      : text;
  const folder = url && folders?.of(url);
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
      {...(image && { className: "lmsImageCard lmsAttachmentCard" })}
      {...(file && { className: "lmsAttachmentCard" })}
      onClick={(event) => {
        event.preventDefault();
        if (url) openLink(url, title || t("lms.link"), event.currentTarget);
      }}
    >
      {image ? (
        <InlineImage key={url} url={url} alt={title} files={files} />
      ) : file ? (
        <>
          <FileTile family={fileFamily(url!)} />
          <span className="lmsAttachmentName">{title}</span>
          <small>
            {[extension(url!).toUpperCase() || "FILE", uploaded]
              .filter(Boolean)
              .join(" · ")}
          </small>
        </>
      ) : (
        domToReact(children(node), { replace })
      )}
    </a>
  );
}

/**
 * Moodle lists attachments as `ul > li > (icon + link, upload time)`. A list
 * holding only attachments becomes a card grid; each item's leftover text
 * (the upload time) joins its card's meta line.
 */
function fileCards(list: Element) {
  const cards = [];
  for (const item of children(list)) {
    if (!(item instanceof Element)) continue;
    const [link, ...others] = linksIn(item);
    if (item.name !== "li" || !link || others.length) return;
    if (!isAttachment(safeUrl(link.attribs.href))) return;
    const uploaded = textOf(item).replace(textOf(link), "").trim();
    if (uploaded.length > 40) return;
    cards.push({ node: link, uploaded });
  }
  return cards.length ? cards : undefined;
}

/** Teacher HTML as the desktop lays it out. Core has already made it safe
 * (`schedule::lms_html`); links are checked again when one is opened. */
function replace(node: DOMNode) {
  if (!(node instanceof Element)) return;
  if (node.name === "a") return <ContentLink node={node} />;
  const cards = /^[uo]l$/.test(node.name) && fileCards(node);
  if (cards)
    return (
      <div className="lmsFileList">
        {cards.map((card, index) => (
          <ContentLink key={index} {...card} />
        ))}
      </div>
    );
}

export const RichContent = memo(function RichContent({
  html,
  ...reading
}: {
  files: FileAccess;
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
