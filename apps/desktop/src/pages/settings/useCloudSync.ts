import { useEffect, useState } from "react";
import { t, type MessageKey } from "../../i18n";
import { errorText } from "../../lib/error-text";
import { desktopBridge } from "../../platform/native";
import type { resolveCapabilities } from "../../platform/capabilities";
import type { CloudSyncState } from "../../platform/desktop-bridge";

/** Core's sync state and the one way the sync pages run an action on it. */
export function useCloudSync(
  caps: ReturnType<typeof resolveCapabilities>,
  notify: (message: string) => void,
) {
  const [sync, setSync] = useState<CloudSyncState | null>(null);
  const [syncError, setSyncError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const bridge = desktopBridge;
  const syncAvailable =
    caps["cloud-sync"].support === "supported" &&
    Boolean(bridge?.cloudSyncState);

  useEffect(() => {
    if (!syncAvailable || !bridge?.cloudSyncState) return;
    let disposed = false;
    void bridge
      .cloudSyncState()
      .then((state) => {
        if (!disposed) setSync(state);
      })
      .catch((error) => {
        if (!disposed)
          setSyncError(
            errorText(error) ?? t("settings.backup.syncIsUnavailable"),
          );
      });
    const stop = bridge.onCloudSyncState?.((state) => {
      if (!disposed) setSync(state);
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [syncAvailable, bridge]);

  // A failed action shows as a toast: the button may be a scroll away from the
  // top of the page. What stays wrong shows in the provider's row.
  const run = async (
    failure: MessageKey,
    action: () => Promise<CloudSyncState | undefined>,
  ) => {
    try {
      setBusy(true);
      const next = await action();
      if (next) setSync(next);
    } catch (error) {
      notify(errorText(error) ?? t(failure));
    } finally {
      setBusy(false);
    }
  };

  const enabled = (sync?.providers ?? []).filter((item) => item.enabled);
  const pending = (sync?.tasks ?? []).some((task) =>
    task.deliveries.some((delivery) => delivery.status !== "completed"),
  );
  const upToDate =
    enabled.length > 0 &&
    !pending &&
    Boolean(sync?.localVersion) &&
    enabled.every((item) => item.syncedVersion === sync?.localVersion);
  // A restore is the newest edit. What this device has not uploaded is in no
  // cloud backup, so restoring over it cannot be undone from the list.
  const restoreWarning = (message: string) =>
    upToDate ? message : `${message} ${t("settings.backup.restoreIsFinal")}`;

  return {
    sync,
    syncError,
    syncAvailable,
    busy,
    run,
    enabled,
    pending,
    upToDate,
    restoreWarning,
  };
}
