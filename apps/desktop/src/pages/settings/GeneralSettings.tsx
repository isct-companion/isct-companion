import { SegmentedControl, Switch } from "@mantine/core";
import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import type { resolveCapabilities } from "../../api/capabilities";
import { nativeOs } from "../../api/desktop-bridge";
import {
  AppLanguageChoice,
  ContentLanguageChoice,
} from "../../features/guide/language-choices";
import { Row, SettingsGroup, SettingsHeader } from "./parts";
import { ResetSettings } from "./ResetSettings";

type Settings = Workspace["settings"];

/**
 * Settings → General: how the app speaks, what closing its window does and
 * resetting the app, which belong to no one feature. Appearance keeps only how
 * the app looks.
 */
export function GeneralSettings({
  data,
  update,
  caps,
  notify,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
}) {
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    update((draft) => {
      draft.settings[key] = value;
      return draft;
    });
  // Only the macOS and Windows shells keep running after the window closes.
  const os = nativeOs();
  const closeOs = os === "macos" || os === "windows" ? os : undefined;
  return (
    <>
      <SettingsHeader title="settings.general.title" />
      <SettingsGroup>
        <Row id="language" group title="common.language">
          <AppLanguageChoice
            value={data.settings.locale}
            onChange={(locale) => set("locale", locale)}
          />
        </Row>
        <Row
          id="content-language"
          group
          title="common.courseAndSyllabusLanguage"
        >
          <ContentLanguageChoice
            value={data.settings.contentLanguage}
            onChange={(language) => set("contentLanguage", language)}
          />
        </Row>
        <Row
          id="bilingual"
          title="settings.appearance.showOneLanguageInBilingual"
        >
          <Switch
            checked={data.settings.lmsBilingualFilter ?? false}
            onChange={(event) =>
              set("lmsBilingualFilter", event.currentTarget.checked)
            }
          />
        </Row>
      </SettingsGroup>
      {closeOs && (
        <SettingsGroup>
          <Row
            id="close-window"
            group
            title="settings.appearance.closeWindow.title"
          >
            <SegmentedControl
              value={data.settings.closeWindow ?? "ask"}
              data={[
                {
                  value: "ask",
                  label: t("settings.appearance.closeWindow.ask"),
                },
                { value: "quit", label: t("common.quit") },
                {
                  value: "background",
                  label: t(
                    closeOs === "macos"
                      ? "window.close.keepInDock"
                      : "window.close.minimizeToTray",
                  ),
                },
              ]}
              onChange={(next) => set("closeWindow", next)}
            />
          </Row>
        </SettingsGroup>
      )}
      <ResetSettings
        locale={data.settings.locale}
        caps={caps}
        notify={notify}
      />
    </>
  );
}
