import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { Tooltip, UiInput } from "../../components/ui";
import { themePreviews } from "../../generated/design/theme-previews";
import {
  Choice,
  MoreOptions,
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";

type Settings = Workspace["settings"];
type ThemeId = NonNullable<Settings["theme"]>;

const themes: { id: ThemeId; title: MessageKey }[] = [
  { id: "warm", title: "settings.main.warm" },
  { id: "cool", title: "settings.main.cool" },
  { id: "paper", title: "settings.main.paper" },
  { id: "mist", title: "settings.main.mist" },
  { id: "moss", title: "settings.main.moss" },
];

/** Five round swatches; choosing one applies and saves at once. */
function ThemeSwatches({
  value,
  onChange,
}: {
  value: ThemeId;
  onChange: (theme: ThemeId) => void;
}) {
  return (
    <div
      className="themeSwatches"
      role="radiogroup"
      aria-label={t("settings.main.theme")}
    >
      {themes.map((theme) => (
        <Tooltip key={theme.id} label={t(theme.title)}>
          <button
            type="button"
            role="radio"
            aria-checked={value === theme.id}
            aria-label={t(theme.title)}
            className="themeSwatch"
            data-theme-value={theme.id}
            style={
              {
                "--swatch-bg-light": themePreviews[theme.id].light.bg,
                "--swatch-surface-light": themePreviews[theme.id].light.surface,
                "--swatch-bg-dark": themePreviews[theme.id].dark.bg,
                "--swatch-surface-dark": themePreviews[theme.id].dark.surface,
              } as React.CSSProperties
            }
            onClick={() => onChange(theme.id)}
          />
        </Tooltip>
      ))}
    </div>
  );
}

export function AppearanceSettings({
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
  return (
    <>
      <SettingsHeader title="settings.appearance.appearance" />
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
          id="appearance-mode"
          group
          title="settings.appearance.lightAndDark"
        >
          <Choice
            value={data.settings.appearance}
            options={[
              { value: "system", label: t("common.automatic") },
              { value: "light", label: t("settings.appearance.light") },
              { value: "dark", label: t("settings.appearance.dark") },
            ]}
            onChange={(appearance) => set("appearance", appearance)}
          />
        </Row>
        <Row id="theme" group title="settings.main.theme">
          <ThemeSwatches
            value={data.settings.theme ?? "warm"}
            onChange={(theme) => set("theme", theme)}
          />
        </Row>
        <Row id="text-size" group title="common.textSize">
          <Choice
            value={data.settings.textSize ?? "medium"}
            options={[
              { value: "small", label: t("settings.appearance.small") },
              { value: "medium", label: t("settings.appearance.medium") },
              { value: "large", label: t("settings.appearance.large") },
            ]}
            onChange={(textSize) => set("textSize", textSize)}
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
      <MoreOptions>
        <Row id="density" group title="settings.appearance.density">
          <Choice
            value={data.settings.density}
            options={[
              {
                value: "comfortable",
                label: t("settings.appearance.comfortable"),
              },
              { value: "compact", label: t("settings.appearance.compact") },
            ]}
            onChange={(density) => set("density", density)}
          />
        </Row>
        <Row id="background" title="settings.appearance.backgroundImage">
          <UiInput
            value={data.settings.customization?.background ?? ""}
            placeholder="https://…"
            onChange={(event) =>
              update((draft) => {
                if (draft.settings.customization)
                  draft.settings.customization.background = event.target.value;
                return draft;
              })
            }
          />
        </Row>
      </MoreOptions>
    </>
  );
}
