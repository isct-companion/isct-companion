import { create } from "zustand";
import { desktopBridge } from "../platform/native";
import type { AppUpdateStatus } from "../platform/desktop-bridge";

// Transport state only: Core schedules the checks, the native updater owns
// verified bytes and install, and every change arrives as `app-update-status`.
export const useAppUpdate = create<{
  status?: AppUpdateStatus;
  pending: boolean;
  /** The person's check. */
  check: () => Promise<void>;
  /** Fetches the signed bundle of the release Core found. */
  download: (version: string) => Promise<void>;
}>((set, get) => {
  const run = async (command: () => Promise<AppUpdateStatus> | undefined) => {
    if (get().pending) return;
    set({ pending: true });
    try {
      const status = await command();
      if (status) set({ status });
    } catch (error) {
      const status = await desktopBridge
        ?.appUpdateState?.()
        .catch(() => undefined);
      if (status) set({ status });
      else
        set({
          status: {
            phase: "error",
            message: String(error),
            signedUpdates: false,
            releaseUrl:
              "https://github.com/isct-companion/isct-companion/releases/latest",
          },
        });
    } finally {
      set({ pending: false });
    }
  };
  return {
    pending: false,
    check: () => run(() => desktopBridge?.checkAppUpdate?.()),
    download: (version) =>
      run(() => desktopBridge?.downloadAppUpdate?.(version)),
  };
});

/** Follows the native updater for the life of the window. */
export function followAppUpdate(): () => void {
  void desktopBridge
    ?.appUpdateState?.()
    .then((status) => useAppUpdate.setState({ status }))
    .catch(() => undefined);
  return (
    desktopBridge?.onAppUpdateStatus?.((status) =>
      useAppUpdate.setState({ status }),
    ) ?? (() => {})
  );
}
