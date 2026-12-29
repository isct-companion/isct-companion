import { useMantineColorScheme } from "@mantine/core";
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import i18n from "@app/i18n";
import type { Workspace } from "@app/lib/model";
import { nativeOs, windowMaterial } from "@app/api/desktop-bridge";

// The page is transparent over the window's material, so the material
// follows the page's light/dark (styles.scss `[data-window-material]`).
const material = windowMaterial();
if (material) document.documentElement.dataset.windowMaterial = material;
// macOS runs the page up under a transparent title bar (lib.rs), so the
// shell keeps the traffic lights' corner clear (title-row.module.scss `[data-os]`).
document.documentElement.dataset.os = nativeOs() ?? "web";

/** Applies the workspace's language and look; true once the chosen
 * language's catalog is in, so the shell never paints in another language
 * first. */
export function useAppearance(data: Workspace | undefined) {
  const locale = data?.settings.locale;
  const [ready, setReady] = useState(false);
  useEffect(() => {
    if (!locale) return;
    let current = true;
    void i18n.changeLanguage(locale).then(() => {
      if (!current) return;
      document.documentElement.lang = locale;
      setReady(true);
    });
    return () => {
      current = false;
    };
  }, [locale]);
  // Values, not the settings object: every commit Core answers with a new
  // one, and setting the window's theme again for it costs a native call.
  const appearance = data?.settings.appearance;
  const theme = data?.settings.theme ?? "warm";
  const textSize = data?.settings.textSize ?? "medium";
  const background = data?.settings.customization?.background;
  const { setColorScheme } = useMantineColorScheme();
  // Mantine's components, which follow the system's changes under "auto". On
  // its own: `setColorScheme` is a new function after each change.
  useEffect(() => {
    if (appearance)
      setColorScheme(appearance === "system" ? "auto" : appearance);
  }, [appearance, setColorScheme]);
  // The generated dark CSS follows system changes through a media query.
  useEffect(() => {
    if (!appearance) return;
    document.documentElement.dataset.appearance = appearance;
    // Background theme (generated/design/themes.css): neutrals only.
    document.documentElement.dataset.theme = theme;
    if (material) {
      void getCurrentWindow()
        .setTheme(appearance === "system" ? null : appearance)
        .catch(() => undefined);
    }
    document.documentElement.dataset.textSize = textSize;
    document.body.style.backgroundImage = background
      ? `url("${background.replaceAll('"', "%22")}")`
      : "";
    document.getElementById("user-app-css")?.remove();
  }, [appearance, theme, textSize, background]);
  return ready;
}
