import { notify } from "../../stores/notifications";
import type { CloudSyncState } from "../../generated/persistence";
import { useMutation } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { t } from "../../i18n";
import { errorText } from "../../lib/error-text";
import { desktopBridge } from "../../api/native";
import { queryClient } from "../../api/query-client";
import type { resolveCapabilities } from "../../api/capabilities";

/** Core's sync state and the one way the sync pages run an action on it. */
export function useCloudSync(caps: ReturnType<typeof resolveCapabilities>) {
  const [sync, setSync] = useState<CloudSyncState | null>(null);
  const [syncError, setSyncError] = useState<string>();
  const bridge = desktopBridge;
  const syncAvailable =
    caps["cloud-sync"].support === "supported" &&
    Boolean(bridge?.onCloudSyncState);

  useEffect(() => {
    if (!syncAvailable) return;
    return bridge?.onCloudSyncState?.(
      (state) => {
        setSync(state);
        setSyncError(undefined);
      },
      (error) => setSyncError(errorText(error)),
    );
  }, [syncAvailable, bridge]);

  // A failed action shows as a toast: the button may be a scroll away from the
  // top of the page. What stays wrong shows in the provider's row.
  const { mutate: run, isPending: busy } = useMutation(
    {
      mutationFn: (action: () => Promise<CloudSyncState | undefined>) =>
        action(),
      onSuccess: (next) => {
        if (next) setSync(next);
      },
      onError: (error) => notify.error(error),
    },
    queryClient,
  );

  const enabled = (sync?.providers ?? []).filter((item) => item.enabled);
  const upToDate = sync?.uploaded ?? false;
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
    upToDate,
    restoreWarning,
  };
}
