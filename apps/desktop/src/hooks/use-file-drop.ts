import { useEffect, useEffectEvent, useState, type RefObject } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getDesktopBridge, nativeOs } from "../api/desktop-bridge";
import { quietly } from "../api/desktop-bridge/helpers";

/** Whether files are held over `area`, which takes them while `enabled`. The
 * system reports a drag to the whole page by position, so what is on top there
 * decides whose it is. */
export function useFileDrop(
  area: RefObject<HTMLElement | null>,
  enabled: boolean,
  onEnter: () => void,
  onDrop: (files: string[]) => void,
): boolean {
  const [over, setOver] = useState(false);
  const moved = useEffectEvent((position?: { x: number; y: number }) => {
    // wry reports points on macOS and pixels on Windows.
    const scale = nativeOs() === "windows" ? window.devicePixelRatio : 1;
    const target =
      position &&
      document.elementFromPoint(position.x / scale, position.y / scale);
    const inside = enabled && Boolean(target && area.current?.contains(target));
    if (inside && !over) onEnter();
    setOver(inside);
    return inside;
  });
  const dropped = useEffectEvent(
    (position: { x: number; y: number }, files: string[]) => {
      if (moved(position)) onDrop(files);
      setOver(false);
    },
  );
  useEffect(() => {
    if (!getDesktopBridge()) return;
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "drop") dropped(payload.position, payload.paths);
      else moved(payload.type === "leave" ? undefined : payload.position);
    });
    return () => {
      void listening.then(quietly).catch(() => undefined);
      setOver(false);
    };
  }, []);
  return over && enabled;
}
