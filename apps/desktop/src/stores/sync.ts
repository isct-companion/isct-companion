import type { SyncSnapshot } from "@app/generated/persistence";
import { useSyncExternalStore } from "react";
import { useShallow } from "zustand/react/shallow";
import { desktopBridge } from "@app/api/desktop-bridge";
import {
  EMPTY_SYNC,
  pageProgress,
  runsFor,
  type PageProgress,
} from "@app/api/sync";

// One subscription for the whole shell: every surface reads the same
// snapshot, which the bridge seeds with `sync_snapshot` and then replaces on
// each `sync-snapshot` event.
let latest: SyncSnapshot = EMPTY_SYNC;
const listeners = new Set<() => void>();
let dispose: (() => void) | undefined;

function subscribe(listener: () => void) {
  listeners.add(listener);
  dispose ??= desktopBridge.onSyncSnapshot((snapshot) => {
    latest = snapshot;
    for (const notify of listeners) notify();
  });
  return () => {
    listeners.delete(listener);
    if (listeners.size) return;
    dispose?.();
    dispose = undefined;
    latest = EMPTY_SYNC;
  };
}

/** Core's latest sync snapshot. Core sends one for every step of a sync, so
 * only a small component that shows most of it reads it whole. */
export function useSync(): SyncSnapshot {
  return useSyncExternalStore(subscribe, () => latest);
}

/** The progress of one page's runs (`runsFor`): the page renders again only
 * when its own numbers change, not at every step of any sync. */
export function useSyncProgress(
  datasets: readonly string[],
  scope?: string,
): PageProgress {
  const pick = useShallow((snapshot: SyncSnapshot) =>
    pageProgress(runsFor(snapshot, datasets, scope)),
  );
  return useSyncExternalStore(subscribe, () => pick(latest));
}
