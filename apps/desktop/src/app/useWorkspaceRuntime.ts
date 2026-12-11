import { retentionDays } from "../lib/course-file-policy";
import { useEffect, useRef, useState } from "react";
import type { Workspace } from "../lib/model";
import type { CapabilityRuntime } from "../platform/capabilities";
import type { NativeCapabilitySnapshot } from "../platform/desktop-bridge";
import { cleanMaterials } from "../platform/course-storage";
import { workspaceActions, workspaceStore } from "../store/workspace";
import { fetchRecords, useRecords } from "../platform/records";
import { desktopBridge } from "../platform/native";
import { notify } from "../components/notifications/notify";

/** How long after launch Core starts building the course finder. */
const FINDER_DELAY_MS = 1500;

export function useWorkspaceRuntime(sourceData: Workspace | undefined) {
  const [schedulerState, setSchedulerState] =
    useState<CapabilityRuntime["background"]["scheduler"]>("off");
  const [nativeCapabilities, setNativeCapabilities] =
    useState<NativeCapabilitySnapshot>();
  const [nativeCapabilitiesReady, setNativeCapabilitiesReady] = useState(false);
  useEffect(() => {
    if (!desktopBridge) return;
    void desktopBridge
      .getRuntimeCapabilities()
      .then(setNativeCapabilities)
      .catch(() => setNativeCapabilities(undefined))
      .finally(() => setNativeCapabilitiesReady(true));
  }, []);
  useEffect(() => {
    void workspaceStore.initialize();
  }, []);

  useEffect(() => {
    if (!sourceData || !nativeCapabilities?.notifications || !desktopBridge)
      return;
    const bridge = desktopBridge;
    let cancelled = false;
    let latest = 0;
    const refreshPermission = async () => {
      if (document.visibilityState === "hidden") return;
      const request = ++latest;
      try {
        // Permission is an OS fact, not a durable user preference. Reconcile
        // through Core after launch and when returning from System Settings.
        const permission = await bridge.getNotificationPermission();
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
  }, [sourceData?.deviceId, nativeCapabilities?.notifications]);

  const tasks = useRecords(
    ["scheduledTasks"],
    Boolean(sourceData),
  )?.scheduledTasks;
  useEffect(() => {
    setSchedulerState(tasks?.some((task) => task.enabled) ? "active" : "off");
  }, [tasks]);
  useEffect(() => {
    // Preview has no runtime; all task admission and timing belong to Core.
    if (!sourceData || !desktopBridge?.runScheduledTask) return;
    let cancelled = false;
    let dispose: (() => void) | undefined;
    void desktopBridge
      .onWorkspaceChanged((event) => {
        void workspaceStore.handleWorkspaceChanged(event).catch(notify.error);
      })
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
  }, [sourceData?.deviceId]);

  // Once per launch, after settings load: drop downloaded course files left unused.
  const cleaned = useRef(false);
  useEffect(() => {
    if (!sourceData || cleaned.current) return;
    cleaned.current = true;
    void cleanMaterials(retentionDays(sourceData.settings)).catch(
      () => undefined,
    );
  }, [Boolean(sourceData)]);
  // Once per launch, a moment after the first page has read what it shows:
  // Core builds the course finder's catalog, which the first search would
  // otherwise wait for. (WKWebView has no requestIdleCallback.)
  const finderPrepared = useRef(false);
  useEffect(() => {
    if (!sourceData || finderPrepared.current || !desktopBridge) return;
    finderPrepared.current = true;
    const bridge = desktopBridge;
    setTimeout(
      () => void bridge.prepareFinder().catch(() => undefined),
      FINDER_DELAY_MS,
    );
  }, [Boolean(sourceData)]);
  return { schedulerState, nativeCapabilities, nativeCapabilitiesReady };
}
