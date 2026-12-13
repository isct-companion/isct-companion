import { extension, fileFamily, previewKind } from "../../lib/file-types";
import { t } from "../../i18n";

/**
 * Teacher HTML as the desktop lays it out: links to pictures and files become
 * cards, and a list of only files a card grid. Core has already made the HTML
 * safe (`schedule::lms_html`); this adds markup and removes nothing for
 * safety. Links are checked again when one is opened.
 */
export function contentCards(html: string): string {
  const { body } = new DOMParser().parseFromString(html, "text/html");
  for (const link of body.querySelectorAll<HTMLElement>("a[href]")) {
    const url = safeUrl(link.getAttribute("href"));
    if (!url) continue;
    if (previewKind(url) === "image") {
      const placeholder = document.createElement("span");
      placeholder.dataset.imageSrc = url;
      placeholder.dataset.imageAlt = link.textContent || t("lms.image");
      link.classList.add("lmsImageCard", "lmsAttachmentCard");
      link.replaceChildren(placeholder, caption(placeholder.dataset.imageAlt));
    } else if (new URL(url).pathname.includes("/pluginfile.php/")) {
      link.className = "lmsAttachmentCard";
      fileCard(link, url);
    }
  }
  fileLists(body);
  return body.innerHTML;
}

function caption(text: string) {
  const span = document.createElement("span");
  span.className = "lmsImageCaption";
  span.textContent = text;
  return span;
}

/** Attachment link → card: type tile, name, and a meta line (type · date).
 * `RichContent` draws the shared `FileTile` in the tile's place. */
function fileCard(link: HTMLElement, url: string) {
  const name = document.createElement("span");
  name.className = "lmsAttachmentName";
  name.textContent =
    link.textContent?.trim() || url.split("/").pop() || t("lms.file");
  const meta = document.createElement("small");
  meta.textContent = extension(url).toUpperCase() || "FILE";
  const tile = document.createElement("span");
  tile.className = "lmsAttachmentTile";
  tile.dataset.family = fileFamily(url);
  link.replaceChildren(tile, name, meta);
}

/**
 * Moodle lists attachments as `ul > li > (icon + link, upload time)`. A list
 * holding only attachment cards becomes a card grid; each item's leftover
 * text (the upload time) joins its card's meta line.
 */
function fileLists(root: HTMLElement) {
  for (const list of [...root.querySelectorAll("ul, ol")].reverse()) {
    const items = [...list.children];
    const cards = items.map((item) => {
      const links = item.querySelectorAll("a");
      const card =
        links.length === 1 &&
        links[0].classList.contains("lmsAttachmentCard") &&
        !links[0].classList.contains("lmsImageCard")
          ? links[0]
          : undefined;
      const rest = card
        ? (item.textContent ?? "").replace(card.textContent ?? "", "").trim()
        : "";
      return item.tagName === "LI" && card && rest.length <= 40
        ? { card, rest }
        : undefined;
    });
    if (!items.length || cards.some((card) => !card)) continue;
    const grid = document.createElement("div");
    grid.className = "lmsFileList";
    for (const { card, rest } of cards as {
      card: HTMLAnchorElement;
      rest: string;
    }[]) {
      if (rest) card.querySelector("small")!.textContent += ` · ${rest}`;
      grid.append(card);
    }
    list.replaceWith(grid);
  }
}

export function safeUrl(raw?: string | null): string | undefined {
  try {
    const url = new URL(raw ?? "");
    return url.protocol === "https:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}
