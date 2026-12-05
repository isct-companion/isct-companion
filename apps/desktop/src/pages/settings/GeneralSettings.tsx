import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { nativeOs } from "../../platform/desktop-bridge";
import {
  Choice,
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";

type Settings = Workspace["settings"];

/**
 * Settings → General: how the app speaks and what closing its window does,
 * the choices that belong to no one feature. Appearance keeps only how the
 * app looks.
 */
export function GeneralSettings({
  data,
  update,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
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
          <Choice
            value={data.settings.locale}
            options={[
              { value: "en", label: "English" },
              { value: "ja", label: "日本語" },
              { value: "zh", label: "中文" },
            ]}
            onChange={(locale) => set("locale", locale)}
          />
        </Row>
        <Row
          id="content-language"
          group
          title="settings.main.schoolContentLanguage"
        >
          <Choice
            value={data.settings.contentLanguage ?? "auto"}
            options={[
              { value: "auto", label: t("common.automatic") },
              { value: "en", label: "English" },
              { value: "ja", label: "日本語" },
            ]}
            onChange={(language) => set("contentLanguage", language)}
          />
        </Row>
        <Row
          id="bilingual"
          title="settings.appearance.showOneLanguageInBilingual"
        >
          <Toggle
            checked={data.settings.lmsBilingualFilter ?? false}
            onChange={(checked) => set("lmsBilingualFilter", checked)}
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
            <Choice
              value={data.settings.closeWindow ?? "ask"}
              options={[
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
    </>
  );
}
