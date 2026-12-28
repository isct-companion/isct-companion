import { Minus, Plus } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { t } from "../../i18n";
import { useReleaseSource } from "./use-release-source";
import { ReaderTools } from "./ReaderPane";
import styles from "./reader.module.scss";
import {
  anchorAt,
  restoreAnchor,
  visibleCentre,
  type ZoomAnchor,
} from "./zoom-anchor";
import { Group, Button, Tooltip } from "@mantine/core";
import { IconButton } from "../../components/ui";

const MIN = 0.25;
const MAX = 8;
const clamp = (value: number) => Math.min(MAX, Math.max(MIN, value));

/**
 * One image reader for course files and past exams: fits the width, scrolls
 * natively like the PDF reader, zooms with pinch, Ctrl-wheel, double-click
 * or the corner buttons around the pointer, and pans by dragging. Written
 * here rather than with a pan-zoom library because those turn the wheel into
 * zoom, and a tall phone scan has to scroll like a page.
 */
export function ImageView({
  src,
  title,
  onBroken,
}: {
  src: string;
  title: string;
  onBroken?: () => void;
}) {
  const stage = useRef<HTMLDivElement>(null);
  const image = useReleaseSource<HTMLImageElement>(src);
  const [natural, setNatural] = useState<{ width: number; height: number }>();
  const [room, setRoom] = useState(0);
  const [zoom, setZoom] = useState(1);
  const zoomRef = useRef(1);
  // The spot under the pointer when a zoom started, kept there after the
  // size changes (zoom-anchor.ts).
  const anchor = useRef<ZoomAnchor | undefined>(undefined);

  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setRoom(element.clientWidth));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const zoomAt = useCallback(
    (value: number, x?: number, y?: number) => {
      const element = stage.current;
      const picture = image.current;
      const next = clamp(value);
      if (!element || !picture || next === zoomRef.current) return;
      const centre = visibleCentre(element);
      anchor.current = anchorAt(picture, x ?? centre.x, y ?? centre.y);
      zoomRef.current = next;
      setZoom(next);
    },
    [image],
  );

  useLayoutEffect(() => {
    const point = anchor.current;
    anchor.current = undefined;
    if (point) restoreAnchor(point);
  }, [zoom]);

  // Ctrl-wheel (and trackpad pinch, which Chromium reports that way) and
  // WebKit's gesture events; a plain wheel keeps scrolling.
  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    let base = 1;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      zoomAt(
        zoomRef.current * Math.exp(-event.deltaY * 0.01),
        event.clientX,
        event.clientY,
      );
    };
    const start = (event: Event) => {
      event.preventDefault();
      base = zoomRef.current;
    };
    const change = (event: Event) => {
      event.preventDefault();
      const gesture = event as Event & {
        scale: number;
        clientX: number;
        clientY: number;
      };
      zoomAt(base * gesture.scale, gesture.clientX, gesture.clientY);
    };
    element.addEventListener("wheel", wheel, { passive: false });
    element.addEventListener("gesturestart", start, { passive: false });
    element.addEventListener("gesturechange", change, { passive: false });
    return () => {
      element.removeEventListener("wheel", wheel);
      element.removeEventListener("gesturestart", start);
      element.removeEventListener("gesturechange", change);
    };
  }, [zoomAt]);

  // Dragging pans whatever overflows.
  const drag = useRef<
    { x: number; y: number; left: number; top: number } | undefined
  >(undefined);
  const [dragging, setDragging] = useState(false);

  const fit =
    natural && room ? Math.min(1, Math.max(room - 24, 1) / natural.width) : 1;
  const width = natural ? natural.width * fit * zoom : undefined;

  return (
    <div className={styles.lmsImageViewer}>
      <div
        ref={stage}
        className={styles.lmsImageStage}
        data-dragging={dragging || undefined}
        onPointerDown={(event) => {
          const element = stage.current;
          if (event.button !== 0 || !element) return;
          drag.current = {
            x: event.clientX,
            y: event.clientY,
            left: element.scrollLeft,
            top: element.scrollTop,
          };
          element.setPointerCapture(event.pointerId);
          setDragging(true);
        }}
        onPointerMove={(event) => {
          const element = stage.current;
          const from = drag.current;
          if (!element || !from) return;
          element.scrollLeft = from.left - (event.clientX - from.x);
          element.scrollTop = from.top - (event.clientY - from.y);
        }}
        onPointerUp={() => {
          drag.current = undefined;
          setDragging(false);
        }}
        onPointerCancel={() => {
          drag.current = undefined;
          setDragging(false);
        }}
        onDoubleClick={(event) =>
          zoomAt(zoomRef.current > 1 ? 1 : 2, event.clientX, event.clientY)
        }
      >
        <img
          ref={image}
          className={styles.lmsImagePreview}
          src={src}
          alt={title}
          draggable={false}
          style={width ? { width } : undefined}
          onLoad={(event) =>
            setNatural({
              width: event.currentTarget.naturalWidth,
              height: event.currentTarget.naturalHeight,
            })
          }
          onError={onBroken}
        />
      </div>
      {/* In a reader the zoom joins its tools in the title row; alone it
          floats over the picture's corner. */}
      <ReaderTools>
        <Group variant="tools" className={styles.lmsImageZoom}>
          <IconButton
            variant="tool"
            label={t("common.zoomOut")}
            disabled={zoom <= MIN}
            onClick={() => zoomAt(zoomRef.current / 1.25)}
          >
            <Minus aria-hidden />
          </IconButton>
          <Tooltip label={t("lms.fitWidth")}>
            <Button variant="tool" color="muted" onClick={() => zoomAt(1)}>
              {Math.round(zoom * 100)}%
            </Button>
          </Tooltip>
          <IconButton
            variant="tool"
            label={t("common.zoomIn")}
            disabled={zoom >= MAX}
            onClick={() => zoomAt(zoomRef.current * 1.25)}
          >
            <Plus aria-hidden />
          </IconButton>
        </Group>
      </ReaderTools>
    </div>
  );
}
