import { errorText } from "../../lib/error-text";
import { Minus, Plus, Search } from "lucide-react";
import {
  Button,
  CloseButton,
  NumberInput,
  PasswordInput,
  Select,
  TextInput,
  Group,
  Stack,
} from "@mantine/core";
import { IconButton } from "../../components/ui";
import { ReaderTools } from "./ReaderPane";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  getDocument,
  GlobalWorkerOptions,
  PasswordResponses,
  TextLayer,
  type PDFDocumentProxy,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import styles from "./reader.module.scss";
import { t } from "../../i18n";
import {
  anchorAt,
  restoreAnchor,
  visibleCentre,
  type ZoomAnchor,
} from "./zoom-anchor";
GlobalWorkerOptions.workerSrc = workerUrl;
// Copied beside the bundle by vite.config.ts. Without CMaps, text in
// non-embedded Japanese fonts (common in LMS handouts) silently disappears.
const pdfjsData = (folder: string) =>
  new URL(`pdfjs/${folder}/`, document.baseURI).href;
const pdfjsAssets = {
  cMapUrl: pdfjsData("cmaps"),
  cMapPacked: true,
  standardFontDataUrl: pdfjsData("standard_fonts"),
  wasmUrl: pdfjsData("wasm"),
  iccUrl: pdfjsData("iccs"),
};
// Canvas budget per page: sharp on Retina without unbounded memory.
const MAX_DPR = 2;
const MAX_PIXELS = 4_000_000;
function PdfPage({
  pdf,
  number,
  width,
  ratio,
}: {
  pdf: PDFDocumentProxy;
  number: number;
  width: number;
  ratio: number;
}) {
  const host = useRef<HTMLDivElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  const text = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(number === 1);
  const [error, setError] = useState("");
  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => setVisible(entries[0].isIntersecting),
      { rootMargin: "200px" },
    );
    if (host.current) observer.observe(host.current);
    return () => observer.disconnect();
  }, []);
  // Leaving the viewport releases the decoded bitmap.
  useEffect(() => {
    if (visible) return;
    paper.current?.querySelectorAll("canvas").forEach((canvas) => {
      canvas.width = 0;
      canvas.height = 0;
    });
    paper.current?.replaceChildren();
    text.current?.replaceChildren();
  }, [visible]);
  useEffect(() => {
    if (!visible) return;
    let disposed = false;
    let render:
      | ReturnType<Awaited<ReturnType<PDFDocumentProxy["getPage"]>>["render"]>
      | undefined;
    let layer: TextLayer | undefined;
    // Draw off-screen and swap in when done, so resizing never flashes blank.
    const canvas = document.createElement("canvas");
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", `${t("lms.page")} ${number}`);
    void pdf
      .getPage(number)
      .then(async (sheet) => {
        if (disposed) return;
        const initial = sheet.getViewport({ scale: 1 });
        const scale = Math.min(
          (width * Math.min(window.devicePixelRatio || 1, MAX_DPR)) /
            initial.width,
          Math.sqrt(MAX_PIXELS / (initial.width * initial.height)),
        );
        canvas.width = Math.floor(initial.width * scale);
        canvas.height = Math.floor(initial.height * scale);
        render = sheet.render({
          canvas,
          viewport: sheet.getViewport({ scale }),
        });
        try {
          await render.promise;
          if (disposed || !paper.current) return;
          paper.current.querySelectorAll("canvas").forEach((old) => {
            old.width = 0;
            old.height = 0;
          });
          paper.current.replaceChildren(canvas);
          if (text.current) {
            const textScale = width / initial.width;
            const next = document.createElement("div");
            text.current.style.setProperty(
              "--total-scale-factor",
              String(textScale),
            );
            layer = new TextLayer({
              textContentSource: sheet.streamTextContent(),
              container: next,
              viewport: sheet.getViewport({ scale: textScale }),
            });
            await layer.render();
            if (!disposed) text.current.replaceChildren(...next.childNodes);
          }
        } finally {
          sheet.cleanup();
        }
      })
      .catch((e) => {
        if (!disposed && e?.name !== "RenderingCancelledException")
          setError(errorText(e));
      });
    return () => {
      disposed = true;
      render?.cancel();
      layer?.cancel();
      if (!canvas.isConnected) {
        canvas.width = 0;
        canvas.height = 0;
      }
    };
  }, [pdf, number, width, visible]);
  return (
    <div
      className={styles.lmsPdfPage}
      ref={host}
      style={{ aspectRatio: `${1 / ratio}` }}
      data-pdf-page={number}
    >
      {error ? (
        <p role="alert">{error}</p>
      ) : (
        <>
          <div ref={paper} className={styles.lmsPdfPaper} />
          <div ref={text} className={styles.lmsPdfText} />
        </>
      )}
    </div>
  );
}
/** Continuous reading; only pages near the viewport own decoded canvases. */
export function PdfDocument({
  src,
  title,
  fileToolbar,
}: {
  src: string;
  title: string;
  fileToolbar?: ReactNode;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [pdf, setPdf] = useState<PDFDocumentProxy>();
  const [width, setWidth] = useState(600);
  // Height/width of each page; mixed portrait/landscape decks are common.
  const [ratios, setRatios] = useState<number[]>([]);
  const [error, setError] = useState("");
  // A PDF that needs its open password, as a browser's viewer asks for it.
  const [locked, setLocked] = useState<{
    wrong: boolean;
    unlock: (password: string) => void;
  }>();
  const [password, setPassword] = useState("");
  const [zoom, setZoom] = useState(1);
  const [page, setPage] = useState(1);
  const [pageInput, setPageInput] = useState("1");
  const [search, setSearch] = useState("");
  const [searchOpen, setSearchOpen] = useState(false);
  const zoomValue = useRef(1);
  zoomValue.current = zoom;
  // The spot a zoom keeps in place, applied once the new size is laid out.
  const anchor = useRef<ZoomAnchor | undefined>(undefined);
  const searchToggle = useRef<HTMLButtonElement>(null);
  /** The page at client height `y`, or the nearest one. */
  const pageAt = (y: number) => {
    let best: HTMLElement | undefined;
    let gap = Infinity;
    for (const page of host.current?.querySelectorAll<HTMLElement>(
      "[data-pdf-page]",
    ) ?? []) {
      const box = page.getBoundingClientRect();
      const distance =
        y < box.top ? box.top - y : y > box.bottom ? y - box.bottom : 0;
      if (distance < gap) {
        gap = distance;
        best = page;
      }
      if (box.top > y) break;
    }
    return best;
  };
  /** Zoom from the toolbar, around the middle of what is shown. */
  const zoomTo = (value: number) => {
    const next = Math.max(0.5, Math.min(3, value));
    const viewport = host.current;
    if (!viewport || next === zoomValue.current) return;
    const centre = visibleCentre(viewport);
    const page = pageAt(centre.y);
    if (page) anchor.current = anchorAt(page, centre.x, centre.y);
    setZoom(next);
  };
  // Before paint: drop the pinch preview's transform and scroll the anchored
  // spot back under the pointer, so a zoom never jumps.
  useLayoutEffect(() => {
    const surface =
      host.current?.querySelector<HTMLElement>("[data-pdf-pages]");
    if (surface) {
      surface.style.transform = "";
      surface.style.transformOrigin = "";
    }
    const point = anchor.current;
    anchor.current = undefined;
    if (point) restoreAnchor(point);
  }, [zoom]);
  const [finding, setFinding] = useState(false);
  const [searchStatus, setSearchStatus] = useState("");
  const searchTask = useRef(0);
  useEffect(
    () => () => {
      searchTask.current++;
    },
    [src],
  );
  useEffect(() => {
    let disposed = false;
    setError("");
    setFinding(false);
    setLocked(undefined);
    setPassword("");
    const task = getDocument({
      url: src,
      disableAutoFetch: true,
      ...pdfjsAssets,
    });
    task.onPassword = (unlock: (password: string) => void, reason: number) => {
      if (!disposed)
        setLocked({
          wrong: reason === PasswordResponses.INCORRECT_PASSWORD,
          unlock,
        });
    };
    void task.promise
      .then(async (doc) => {
        if (disposed) return;
        setLocked(undefined);
        const ratioOf = async (number: number) => {
          const size = (await doc.getPage(number)).getViewport({ scale: 1 });
          return size.height / size.width;
        };
        const first = await ratioOf(1);
        if (disposed) return;
        const known = Array<number>(doc.numPages).fill(first);
        setRatios(known);
        setPdf(doc);
        // Page sizes only need each page's dictionary, not its content.
        for (let number = 2; number <= doc.numPages && !disposed; number++) {
          known[number - 1] = await ratioOf(number);
          if (number % 20 === 0 || number === doc.numPages)
            if (!disposed) setRatios([...known]);
        }
      })
      .catch((e) => {
        if (!disposed) setError(errorText(e));
      });
    return () => {
      disposed = true;
      // Activity keeps state on hide, but its effect cleanup closes this worker.
      setPdf(undefined);
      void task.destroy();
    };
  }, [src]);
  useEffect(() => {
    // First size applies at once; later ones settle before pages re-render.
    let timer: ReturnType<typeof setTimeout> | undefined;
    let measured = false;
    const observer = new ResizeObserver((entries) => {
      const next = Math.max(200, Math.round(entries[0].contentRect.width));
      clearTimeout(timer);
      if (!measured) {
        measured = true;
        setWidth(next);
      } else timer = setTimeout(() => setWidth(next), 150);
    });
    if (host.current) observer.observe(host.current);
    return () => {
      clearTimeout(timer);
      observer.disconnect();
    };
  }, []);
  useEffect(() => {
    if (!pdf || !host.current || typeof IntersectionObserver === "undefined")
      return;
    const shown = new Map<number, number>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const number = Number((entry.target as HTMLElement).dataset.pdfPage);
          if (entry.isIntersecting) shown.set(number, entry.intersectionRatio);
          else shown.delete(number);
        }
        const best = [...shown].sort((a, b) => b[1] - a[1])[0];
        if (best) {
          setPage(best[0]);
          setPageInput(String(best[0]));
        }
      },
      { threshold: [0, 0.25, 0.5, 0.75, 1] },
    );
    host.current
      .querySelectorAll("[data-pdf-page]")
      .forEach((element) => observer.observe(element));
    return () => observer.disconnect();
  }, [pdf]);
  useEffect(() => {
    const viewport = host.current;
    if (!viewport) return;
    let base = zoomValue.current,
      pending = base,
      gesturing = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let touchDistance = 0;
    // Where the pointer was at the last gesture step.
    let pointerX = 0,
      pointerY = 0;
    const pages = () => viewport.querySelector<HTMLElement>("[data-pdf-pages]");
    const commit = () => {
      clearTimeout(timer);
      timer = undefined;
      if (pending === zoomValue.current) {
        const surface = pages();
        if (surface) {
          surface.style.transform = "";
          surface.style.transformOrigin = "";
        }
      } else {
        // Measured with the preview transform still on, so the spot the
        // person sees under the pointer is the one kept there; the layout
        // effect removes the transform and scrolls.
        const page = pageAt(pointerY);
        if (page) anchor.current = anchorAt(page, pointerX, pointerY);
        zoomValue.current = pending;
        setZoom(pending);
      }
      base = pending;
    };
    const preview = (value: number, x: number, y: number) => {
      pointerX = x;
      pointerY = y;
      pending = Math.max(0.5, Math.min(3, value));
      const surface = pages();
      if (surface) {
        if (!surface.style.transform) {
          const bounds = surface.getBoundingClientRect();
          surface.style.transformOrigin = `${x - bounds.left}px ${y - bounds.top}px`;
        }
        surface.style.transform = `scale(${pending / base})`;
      }
      clearTimeout(timer);
      timer = setTimeout(commit, 140);
    };
    const start = (event: Event) => {
      event.preventDefault();
      gesturing = true;
      base = zoomValue.current;
      clearTimeout(timer);
    };
    const change = (event: Event) => {
      event.preventDefault();
      const gesture = event as Event & {
        scale: number;
        clientX: number;
        clientY: number;
      };
      preview(base * gesture.scale, gesture.clientX, gesture.clientY);
      // Keep the original gesture scale until its end; no canvas redraw per frame.
      clearTimeout(timer);
    };
    const end = (event: Event) => {
      event.preventDefault();
      gesturing = false;
      commit();
    };
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey || gesturing) return;
      event.preventDefault();
      // A new wheel gesture starts from the zoom shown now, which the zoom
      // menu may have changed since this effect ran.
      const from = timer ? pending : zoomValue.current;
      preview(
        from * Math.exp(-event.deltaY * 0.01),
        event.clientX,
        event.clientY,
      );
    };
    const distance = (touches: TouchList) =>
      Math.hypot(
        touches[0].clientX - touches[1].clientX,
        touches[0].clientY - touches[1].clientY,
      );
    const touchStart = (event: TouchEvent) => {
      if (event.touches.length === 2 && !gesturing) {
        base = zoomValue.current;
        touchDistance = distance(event.touches);
      }
    };
    const touchMove = (event: TouchEvent) => {
      if (event.touches.length !== 2 || !touchDistance || gesturing) return;
      event.preventDefault();
      preview(
        (base * distance(event.touches)) / touchDistance,
        (event.touches[0].clientX + event.touches[1].clientX) / 2,
        (event.touches[0].clientY + event.touches[1].clientY) / 2,
      );
      clearTimeout(timer);
    };
    const touchEnd = () => {
      if (touchDistance && !gesturing) {
        touchDistance = 0;
        commit();
      }
    };
    viewport.addEventListener("gesturestart", start, { passive: false });
    viewport.addEventListener("gesturechange", change, { passive: false });
    viewport.addEventListener("gestureend", end, { passive: false });
    viewport.addEventListener("wheel", wheel, { passive: false });
    viewport.addEventListener("touchstart", touchStart, { passive: true });
    viewport.addEventListener("touchmove", touchMove, { passive: false });
    viewport.addEventListener("touchend", touchEnd);
    viewport.addEventListener("touchcancel", touchEnd);
    return () => {
      clearTimeout(timer);
      viewport.removeEventListener("gesturestart", start);
      viewport.removeEventListener("gesturechange", change);
      viewport.removeEventListener("gestureend", end);
      viewport.removeEventListener("wheel", wheel);
      viewport.removeEventListener("touchstart", touchStart);
      viewport.removeEventListener("touchmove", touchMove);
      viewport.removeEventListener("touchend", touchEnd);
      viewport.removeEventListener("touchcancel", touchEnd);
    };
  }, [zoom]);
  function goToPage() {
    const number = Math.max(
      1,
      Math.min(pdf?.numPages || 1, Number(pageInput) || page),
    );
    host.current
      ?.querySelector(`[data-pdf-page="${number}"]`)
      ?.scrollIntoView({ block: "start" });
    setPage(number);
    setPageInput(String(number));
  }
  function closeSearch() {
    searchTask.current++;
    setFinding(false);
    setSearchOpen(false);
    searchToggle.current?.focus();
  }
  /** Finds the next (1) or previous (-1) page with the term, wrapping. */
  async function find(step: 1 | -1) {
    const term = search.trim().toLocaleLowerCase();
    if (!term || !pdf) return;
    const task = ++searchTask.current;
    setFinding(true);
    setSearchStatus("");
    try {
      for (let offset = 0; offset < pdf.numPages; offset++) {
        const count = pdf.numPages;
        const away = step * (offset + (searchStatus ? 1 : 0));
        const number = ((((page - 1 + away) % count) + count) % count) + 1;
        const sheet = await pdf.getPage(number);
        // WKWebView supports stream readers but not ReadableStream async iteration.
        const reader = sheet.streamTextContent().getReader();
        const words: string[] = [];
        try {
          for (;;) {
            const chunk = await reader.read();
            if (task !== searchTask.current) {
              await reader.cancel();
              return;
            }
            if (chunk.done) break;
            words.push(
              ...chunk.value.items.map(
                (item: { str?: string }) => item.str || "",
              ),
            );
          }
        } finally {
          reader.releaseLock();
        }
        const text = words.join(" ").toLocaleLowerCase();
        if (text.includes(term)) {
          host.current
            ?.querySelector(`[data-pdf-page="${number}"]`)
            ?.scrollIntoView({ block: "start" });
          setPage(number);
          setPageInput(String(number));
          setSearchStatus(`${t("lms.page")} ${number}`);
          return;
        }
      }
      setSearchStatus(t("lms.noMatches"));
    } catch (error) {
      if (task === searchTask.current)
        setSearchStatus(`${t("lms.searchUnavailable")} · ${errorText(error)}`);
    } finally {
      if (task === searchTask.current) setFinding(false);
    }
  }
  return (
    <div className={styles.lmsPdfReader}>
      <ReaderTools>
        <div className={styles.lmsPdfHeader}>
          <div
            className={styles.lmsPdfControls}
            role="toolbar"
            aria-label={t("lms.pdfTools")}
          >
            <Group variant="tools" className={styles.lmsPdfPagination}>
              <NumberInput
                classNames={{ input: styles.lmsPdfPageInput }}
                variant="unstyled"
                hideControls
                aria-label={t("lms.page")}
                min={1}
                max={pdf?.numPages || 1}
                value={pageInput}
                onChange={(value) => setPageInput(String(value))}
                onBlur={goToPage}
                onKeyDown={(e) => {
                  if (e.key === "Enter") goToPage();
                }}
              />
              <span>/ {pdf?.numPages || "—"}</span>
            </Group>
            <Group variant="tools">
              <IconButton
                variant="tool"
                label={t("common.zoomOut")}
                disabled={zoom <= 0.5}
                onClick={() => zoomTo(zoom - 0.25)}
              >
                <Minus aria-hidden />
              </IconButton>
              <Select
                w={104}
                variant="unstyled"
                aria-label={t("lms.zoom")}
                value={String(zoom)}
                onChange={(value) => zoomTo(Number(value))}
                data={[...new Set([0.5, 0.75, 1, 1.25, 1.5, 2, 3, zoom])]
                  .sort((a, b) => a - b)
                  .map((value) => ({
                    value: String(value),
                    label:
                      value === 1
                        ? t("lms.fitWidth")
                        : `${Math.round(value * 100)}%`,
                  }))}
              />
              <IconButton
                variant="tool"
                label={t("common.zoomIn")}
                disabled={zoom >= 3}
                onClick={() => zoomTo(zoom + 0.25)}
              >
                <Plus aria-hidden />
              </IconButton>
            </Group>
            <IconButton
              variant="round"
              ref={searchToggle}
              label={t("lms.findInDocument")}
              aria-expanded={searchOpen}
              onClick={() => setSearchOpen((value) => !value)}
            >
              <Search aria-hidden />
            </IconButton>
          </div>
          {fileToolbar}
        </div>
      </ReaderTools>
      {searchOpen && (
        <form
          className={styles.lmsPdfSearch}
          role="search"
          onSubmit={(event) => {
            event.preventDefault();
            void find(1);
          }}
        >
          <TextInput
            className={styles.lmsPdfSearchInput}
            variant="unstyled"
            autoFocus
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                event.preventDefault();
                closeSearch();
              } else if (event.key === "Enter" && event.shiftKey) {
                event.preventDefault();
                void find(-1);
              }
            }}
            aria-label={t("lms.findInDocument")}
            placeholder={t("lms.findInDocument")}
            value={search}
            onChange={(e) => {
              searchTask.current++;
              setFinding(false);
              setSearch(e.target.value);
              setSearchStatus("");
            }}
          />
          <span role="status">{searchStatus}</span>
          <Button
            variant="subtle"
            disabled={finding || !pdf || !search.trim()}
            onClick={() => void find(-1)}
          >
            {t("lms.findPrevious")}
          </Button>
          <Button
            type="submit"
            variant="subtle"
            disabled={finding || !pdf || !search.trim()}
          >
            {t(finding ? "lms.searching" : "lms.findNext")}
          </Button>
          <CloseButton
            aria-label={t("lms.closeSearch")}
            onClick={closeSearch}
          />
        </form>
      )}
      <div className={styles.lmsPdfDocument} ref={host} aria-label={title}>
        <div
          className={styles.lmsPdfPages}
          data-pdf-pages
          style={{ width: `${zoom * 100}%` }}
        >
          {locked ? (
            <Stack
              component="form"
              gap="spaceRowGap"
              className={styles.lmsPdfPassword}
              onSubmit={(event) => {
                event.preventDefault();
                if (!password) return;
                locked.unlock(password);
                setLocked(undefined);
                setPassword("");
              }}
            >
              <p role={locked.wrong ? "alert" : undefined}>
                {t(
                  locked.wrong
                    ? "lms.pdfPasswordWrong"
                    : "lms.pdfNeedsPassword",
                )}
              </p>
              <PasswordInput
                value={password}
                autoComplete="off"
                autoFocus
                aria-label={t("lms.pdfPassword")}
                placeholder={t("lms.pdfPassword")}
                onChange={(event) => setPassword(event.currentTarget.value)}
              />
              <Button type="submit" disabled={!password}>
                {t("lms.openPdf")}
              </Button>
            </Stack>
          ) : error ? (
            <p role="alert">{error}</p>
          ) : pdf ? (
            Array.from({ length: pdf.numPages }, (_, i) => (
              <PdfPage
                key={i}
                pdf={pdf}
                number={i + 1}
                width={width * zoom}
                ratio={ratios[i] ?? ratios[0]}
              />
            ))
          ) : (
            <p role="status">{t("lms.loadingPDF")}</p>
          )}
        </div>
      </div>
    </div>
  );
}
