import { t } from "@app/i18n";
import { errorText } from "@app/lib/error-text";
import { desktopBridge } from "@app/api/desktop-bridge";
import { saveExportFile } from "./save-export";
import { tokyoToday } from "@app/lib/clock";

/** Saving and copying Core's redacted log, from wherever a page offers it. */
export const applicationLogs = {
  save: (notify: (message: string) => void) =>
    void saveExportFile(
      `IsctCompanion-logs-${tokyoToday()}.txt`,
      () => desktopBridge.exportApplicationLogs(),
      notify,
    ),
  copy: (notify: (message: string) => void) =>
    void desktopBridge
      .copyApplicationLogs()
      .then(() => notify(t("settings.credentialImport.copied")))
      .catch((reason: unknown) => notify(errorText(reason))),
};
