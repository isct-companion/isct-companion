import { changesCommitted } from "@app/api/query-client";
import { useEffect, useRef, useState } from "react";
import type { Workspace } from "@app/lib/model";
import type { NativeCapabilitySnapshot } from "@app/api/desktop-bridge";
import { workspaceActions, workspaceStore } from "@app/stores/workspace";
import { fetchRecords } from "@app/api/records";
import { desktopBridge } from "@app/api/desktop-bridge";
import { notify } from "@app/stores/notifications";

/** How long after launch Core starts building the course finder. */
const FINDER_DELAY_MS = 1500;

export function useWorkspaceRuntime(sourceData: Workspace | undefined) {
  const [nativeCapabilities, setNativeCapabilities] =
    useState<NativeCapabilitySnapshot>();
  const [nativeCapabilitiesReady, setNativeCapabilitiesReady] = useState(false);
  useEffect(() => {
    void desktopBridge
      .getRuntimeCapabilities()
      .then(setNativeCapabilities)
      .catch(() => setNativeCapabilities(undefined))
      .finally(() => setNativeCapabilitiesReady(true));
  }, []);
  useEffect(() => {
    void workspaceStore.initialize();
  }, []);

  // Set once the first settings answer is in; it does not change after.
  const deviceId = sourceData?.deviceId;
  const notifications = nativeCapabilities?.notifications;
  useEffect(() => {
    if (!deviceId || !notifications) return;
    let cancelled = false;
    let latest = 0;
    const refreshPermission = async () => {
      if (document.visibilityState === "hidden") return;
      const request = ++latest;
      try {
        // Permission is an OS fact, not a durable user preference. Reconcile
        // through Core after launch and when returning from System Settings.
        const permission = await desktopBridge.getNotificationPermission();
        if (cancelled || request !== latest) return;
        const { settings } = await fetchRecords([]);
        if (settings.notifications.localPermission === permission) return;
        await workspaceActions.setSettings({
          notifications: { localPermission: permission },
        });
      } catch (error) {
        // A read failure must never turn into a persisted "denied".
        console.error("Could not refresh notification permission", error);
      }
    };
    void refreshPermission();
    window.addEventListener("focus", refreshPermission);
    document.addEventListener("visibilitychange", refreshPermission);
    return () => {
      cancelled = true;
      window.removeEventListener("focus", refreshPermission);
      document.removeEventListener("visibilitychange", refreshPermission);
    };
  }, [deviceId, notifications]);

  useEffect(() => {
    if (!deviceId) return;
    let cancelled = false;
    let dispose: (() => void) | undefined;
    void desktopBridge
      .onWorkspaceChanged(({ changes, seq }) => changesCommitted(changes, seq))
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
          return;
        }
        dispose = unlisten;
        // Listening is asynchronous. Read everything again only after
        // actual registration, closing the gap between read and subscribe.
        return workspaceStore.reload();
      })
      .catch(notify.error);
    return () => {
      cancelled = true;
      dispose?.();
    };
  }, [deviceId]);

  // Once per launch, a moment after the first page has read what it shows:
  // Core builds the course finder's catalog, which the first search would
  // otherwise wait for. (WKWebView has no requestIdleCallback.)
  const finderPrepared = useRef(false);
  useEffect(() => {
    if (!deviceId || finderPrepared.current) return;
    finderPrepared.current = true;
    setTimeout(
      () => void desktopBridge.prepareFinder().catch(() => undefined),
      FINDER_DELAY_MS,
    );
  }, [deviceId]);
  return { nativeCapabilities, nativeCapabilitiesReady };
}
