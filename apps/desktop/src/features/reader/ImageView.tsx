import { listenForZoom } from "./zoom-gesture";
import { Minus, Plus } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useDrag, useElementSize, useMergedRef } from "@mantine/hooks";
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
 * or its buttons around the pointer, and pans by dragging. Written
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
  const [zoom, setZoom] = useState(1);
  const zoomRef = useRef(1);
  // The spot under the pointer when a zoom started, kept there after the
  // size changes (zoom-anchor.ts).
  const anchor = useRef<ZoomAnchor | undefined>(undefined);

  const { ref: sized, width: room } = useElementSize({ box: "content-box" });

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

  useEffect(() => {
    if (!stage.current) return;
    let base = 1;
    return listenForZoom(stage.current, {
      start: () => {
        base = zoomRef.current;
      },
      pinch: (scale, x, y) => zoomAt(base * scale, x, y),
      wheel: (factor, x, y) => zoomAt(zoomRef.current * factor, x, y),
    });
  }, [zoomAt]);

  // Dragging pans whatever overflows.
  const from = useRef({ left: 0, top: 0 });
  const { ref: dragged, active: dragging } = useDrag<HTMLDivElement>(
    ({ first, movement: [x, y] }) => {
      const element = stage.current;
      if (!element) return;
      if (first)
        from.current = { left: element.scrollLeft, top: element.scrollTop };
      element.scrollLeft = from.current.left - x;
      element.scrollTop = from.current.top - y;
    },
  );
  const stageRef = useMergedRef(stage, sized, dragged);

  const fit = natural && room ? Math.min(1, room / natural.width) : 1;
  const width = natural ? natural.width * fit * zoom : undefined;

  return (
    <div className={styles.lmsImageViewer} data-fill>
      <div
        ref={stageRef}
        className={styles.lmsImageStage}
        data-dragging={dragging || undefined}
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
      <ReaderTools>
        <Group variant="tools">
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
