import { useState } from "react";
import { chooseAction, confirmAction } from "../../components/confirm";
import { Row, SettingsGroup, SettingsHeader } from "../../components/forms";
import { UiButton } from "../../components/ui";
import { t } from "../../i18n";
import { formatDay } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import type { resolveCapabilities } from "../../platform/capabilities";
import { desktopBridge } from "../../platform/native";
import { workspaceActions } from "../../store/workspace";
import { providerName } from "./BackupSettings";
import { RestoreDiff } from "./RestoreDiff";
import { useCloudSync } from "./useCloudSync";

/** The versions the clouds keep, newest first, to restore one. Core merges the
 * clouds' copies and thins them (cloud_sync::history). */
export function CloudBackups({
  data,
  caps,
  notify,
  back,
}: {
  data: Workspace;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
  back: () => void;
}) {
  const { sync, busy, run } = useCloudSync(caps, notify);
  /** The version being compared with this device. */
  const [comparing, setComparing] = useState<string>();
  const when = (iso: string) =>
    formatDay(iso, data.settings.locale, { time: true });
  const restore = ({ id, savedAt }: { id: string; savedAt: string }) =>
    run("settings.backup.couldNotRestore", async () => {
      setComparing(id);
      const preview = await desktopBridge
        ?.previewCloudRestore?.(id)
        .finally(() => setComparing(undefined));
      if (!preview) return undefined;
      const title = t("restorePreview.title", { date: when(savedAt) });
      if (!Object.values(preview.changes).some((items) => items.length)) {
        await chooseAction(
          t("restorePreview.same"),
          [{ id: "close", label: t("restorePreview.close") }],
          { title },
        );
        return undefined;
      }
      if (
        !(await confirmAction(
          <RestoreDiff preview={preview} locale={data.settings.locale} />,
          t("common.restore"),
          { title },
        ))
      )
        return undefined;
      const next = await desktopBridge?.restoreCloudVersion?.(id);
      await workspaceActions.refreshSchool();
      notify(t("settings.backup.restoredTheEarlierVersion"));
      return next;
    });

  return (
    <>
      <UiButton className="textButton settingsBack" onClick={back}>
        ‹ {t("settings.main.backup")}
      </UiButton>
      <SettingsHeader title="settings.backup.cloudBackups" />
      <SettingsGroup
        footer={t("settings.backup.historyKeepsRecentDailyWeekly")}
      >
        {(sync?.history ?? []).map((version) => (
          <Row
            key={version.id}
            group
            titleText={when(version.savedAt)}
            hint={[
              version.device,
              version.providers.map((p) => providerName[p]).join(" / "),
            ].join(" · ")}
          >
            <UiButton
              className="button small"
              disabled={busy || sync?.syncing}
              onClick={() => void restore(version)}
            >
              {t(
                comparing === version.id
                  ? "restorePreview.comparing"
                  : "common.restore",
              )}
            </UiButton>
          </Row>
        ))}
      </SettingsGroup>
    </>
  );
}
