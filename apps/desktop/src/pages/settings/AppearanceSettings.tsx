import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { Radio, TextInput, Tooltip, Group } from "@mantine/core";
import { themePreviews } from "../../generated/design/theme-previews";
import {
  Choice,
  MoreOptions,
  Row,
  SettingsGroup,
  SettingsHeader,
} from "../../components/forms";
import styles from "./settings.module.scss";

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
    <Radio.Group
      aria-label={t("settings.main.theme")}
      value={value}
      onChange={(next) => onChange(next as ThemeId)}
    >
      <Group
        gap="space5"
        justify="flex-end"
        wrap="nowrap"
        className={styles.themeSwatches}
      >
        {/* The five differ only slightly, so the chosen one is also named. */}
        <span aria-hidden>
          {t(themes.find((theme) => theme.id === value)!.title)}
        </span>
        {themes.map((theme) => (
          <Tooltip key={theme.id} label={t(theme.title)}>
            <Radio.Card
              value={theme.id}
              aria-label={t(theme.title)}
              className={styles.themeSwatch}
              data-theme-value={theme.id}
              style={
                {
                  "--swatch-bg-light": themePreviews[theme.id].light.bg,
                  "--swatch-surface-light":
                    themePreviews[theme.id].light.surface,
                  "--swatch-bg-dark": themePreviews[theme.id].dark.bg,
                  "--swatch-surface-dark": themePreviews[theme.id].dark.surface,
                } as React.CSSProperties
              }
            />
          </Tooltip>
        ))}
      </Group>
    </Radio.Group>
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
          <TextInput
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
