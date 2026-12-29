import type { AppLastInstall } from "@app/generated/persistence";
import { t } from "@app/i18n";

export function lastInstallText(last: AppLastInstall) {
  switch (last.outcome) {
    case "installed":
      return t("app.updatedToVersion", { version: last.version });
    case "incomplete":
      return t("app.theUpdateToVersionDid", { version: last.version });
    case "failed":
      return t("app.installingVersionFailed", { version: last.version });
  }
}
