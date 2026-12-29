import { notify } from "./notifications";
import { create } from "zustand";
import { desktopBridge } from "@app/api/desktop-bridge";
import type { AppUpdateStatus } from "@app/api/desktop-bridge";

export const useAppUpdate = create<{
  status?: AppUpdateStatus;
  pending: boolean;
  check: () => Promise<void>;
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
      await run(() => desktopBridge.checkAppUpdate());
    },
    download: async (version) =>
      (await run(() => desktopBridge.downloadAppUpdate(version))) ?? false,
  };
});
