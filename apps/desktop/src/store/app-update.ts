import { notify } from "../components/notifications/notify";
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
  download: (version: string) => Promise<boolean>;
}>((set, get) => {
  const run = async <T>(command: () => Promise<T> | undefined) => {
    if (get().pending) return;
    set({ pending: true });
    try {
      return await command();
    } catch (error) {
      notify.error(error);
    } finally {
      set({ pending: false });
    }
  };
  return {
    pending: false,
    check: async () => {
      await run(() => desktopBridge?.checkAppUpdate?.());
    },
    download: async (version) =>
      (await run(() => desktopBridge?.downloadAppUpdate?.(version))) ?? false,
  };
});

/** Follows the native updater for the life of the window. */
export function followAppUpdate(): () => void {
  return (
    desktopBridge?.onAppUpdateStatus?.((status) =>
      useAppUpdate.setState({ status }),
    ) ?? (() => {})
  );
}
