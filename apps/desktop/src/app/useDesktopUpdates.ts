import { useEffect } from "react";
import { notify } from "../components/notifications/notify";
import { desktopBridge } from "../platform/native";
import type { NoticeDialog } from "../components/confirm";
import { workspaceActions, workspaceStore } from "../store/workspace";
import { t } from "../i18n";
import type { AppUpdateStatus } from "../platform/desktop-bridge";
import { followAppUpdate, useAppUpdate } from "../store/app-update";
import { lastInstallText } from "../lib/app-update-text";

let installReported = false;

async function install(status: AppUpdateStatus, version: string) {
  if (!status.signedUpdates) {
    await desktopBridge?.openExternal(status.releaseUrl);
    return;
  }
  if (status.phase !== "ready") await useAppUpdate.getState().download(version);
  const current = useAppUpdate.getState().status;
  if (current?.version !== version || current.phase !== "ready") return;
  await workspaceStore.flush();
  await desktopBridge?.installAppUpdate?.(version);
}

export function useDesktopUpdates(
  ready: boolean,
  automatic = false,
): NoticeDialog | undefined {
  const status = useAppUpdate((state) => state.status);
  // Core checks on its own schedule; this only listens.
  useEffect(() => {
    if (!ready) return;
    return followAppUpdate();
  }, [ready]);

  useEffect(() => {
    if (status?.lastInstall?.outcome !== "installed" || installReported) return;
    installReported = true;
    notify.info(lastInstallText(status.lastInstall));
  }, [status?.lastInstall]);

  const version = status?.version;
  if (!ready || !status?.prompt || !version) return;
  const downloaded = status.phase === "ready";
  if (!downloaded && (status.phase !== "available" || automatic)) return;
  return {
    id: `update:${version}`,
    title: t("appUpdate.prompt.title"),
    message: t(
      downloaded ? "appUpdate.prompt.ready" : "appUpdate.prompt.available",
      { version },
    ),
    choices: [
      { id: "off", label: t("appUpdate.prompt.turnOff") },
      { id: "skip", label: t("appUpdate.prompt.skip") },
      {
        id: "update",
        label: t(
          downloaded
            ? "settings.about.installAndQuit"
            : "appUpdate.prompt.update",
        ),
      },
    ],
    onChoice: (choice) => {
      if (choice === "update")
        void install(status, version).catch(notify.error);
      if (choice === "skip" || choice === "off")
        void workspaceActions
          .updateSettings((draft) => {
            if (choice === "skip") draft.settings.skippedAppVersion = version;
            else draft.settings.appUpdateChecks = false;
            return draft;
          })
          .catch(notify.error);
    },
  };
}
