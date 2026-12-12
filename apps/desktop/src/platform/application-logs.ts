import { t } from "../i18n";
import { errorText } from "../lib/error-text";
import { tokyoDate } from "../lib/civil-date";
import { desktopBridge } from "./native";
import { saveExportFile } from "./save-export";
import { wallNow } from "./use-clock";

/** Saving and copying Core's redacted log, from wherever a page offers it. */
export const applicationLogs = {
  /** Whether this build can hand the log out at all. */
  available: () =>
    Boolean(
      desktopBridge?.exportApplicationLogs && desktopBridge.copyApplicationLogs,
    ),
  save: (notify: (message: string) => void) =>
    void saveExportFile(
      `IsctCompanion-logs-${tokyoDate(new Date(wallNow()))}.txt`,
      () => desktopBridge!.exportApplicationLogs!(),
      notify,
    ),
  copy: (notify: (message: string) => void) =>
    void desktopBridge!.copyApplicationLogs!()
      .then(() => notify(t("settings.credentialImport.copied")))
      .catch((reason: unknown) =>
        notify(errorText(reason) ?? t("settings.otp.copyFailed")),
      ),
};
