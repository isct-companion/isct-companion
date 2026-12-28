import { t } from "../i18n";
import { desktopBridge } from "../api/native";

let pending: Promise<void> | undefined;

/** One authoritative native hide per route departure. */
export const schoolWebExit = {
  get pending() {
    return Boolean(pending);
  },
  settled(): Promise<void> {
    return pending ?? Promise.resolve();
  },
  close(): Promise<void> {
    if (pending) return pending;
    pending = Promise.resolve()
      .then(async () => {
        if (
          desktopBridge?.hideSchoolWeb &&
          (await desktopBridge.hideSchoolWeb()) !== true
        ) {
          throw new Error(t("schoolWebExit.theSchoolPageCouldNot"));
        }
      })
      .finally(() => {
        pending = undefined;
      });
    return pending;
  },
};

export const hideNativeSchoolWeb = () => schoolWebExit.close();
