import { useSettings } from "../stores/settings";
import type { SchoolProfileSession } from "../generated/persistence";
import { notify } from "../stores/notifications";
import { Tooltip, UnstyledButton } from "@mantine/core";
import { t } from "../i18n";
import { desktopBridge } from "../api/native";
import { popupNativeMenu } from "../platform/native-menu";
import { progressLine } from "../api/sync";
import { retry } from "../api/sync-intents";
import { schoolSessions } from "../api/school-session";
import { useSync } from "../stores/sync";
import {
  statusMenu,
  statusOverview,
  type StatusMenuAction,
} from "../features/sync/sync-text";
import styles from "./school-status.module.scss";

/** The school status at the very foot of the rail: one dot whose colour
 * says whether the school sites are connected, updating, paused or need the
 * person. It opens a native menu (`statusMenu`) with each account, what is
 * running, each failure with its Retry, and Refresh. */
export function SchoolStatusDot({
  scienceSession,
  tokyoTechSession,
  refresh,
}: {
  scienceSession: SchoolProfileSession | undefined;
  tokyoTechSession: SchoolProfileSession | undefined;
  refresh?: () => void;
}) {
  const { locale } = useSettings();
  const snapshot = useSync();
  const line = progressLine(snapshot);
  const overview = statusOverview(
    snapshot,
    line,
    [scienceSession, tokyoTechSession],
    locale,
  );
  const run = (action: StatusMenuAction) => {
    switch (action.kind) {
      case "retryAccount":
        if (desktopBridge)
          void schoolSessions
            .retry(desktopBridge, action.profile)
            .catch(notify.error);
        return;
      case "retrySync":
        retry(action.plan);
        return;
      case "refresh":
        refresh?.();
    }
  };
  const open = () =>
    void popupNativeMenu(
      statusMenu(
        snapshot,
        line,
        { science: scienceSession, "tokyo-tech": tokyoTechSession },
        locale,
        refresh !== undefined,
      ).map((entry) =>
        entry.kind === "action"
          ? { kind: "action", text: entry.text, run: () => run(entry.action) }
          : entry,
      ),
    ).catch(notify.error);
  return (
    <Tooltip label={overview.text} position="right">
      <UnstyledButton
        className={styles.schoolStatusDot}
        data-kind={overview.kind}
        aria-haspopup="menu"
        aria-label={`${t("app.schoolConnectionStatus")}: ${overview.text}`}
        onClick={open}
      >
        <i aria-hidden="true" />
      </UnstyledButton>
    </Tooltip>
  );
}
