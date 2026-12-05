import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import i18n from "../i18n";
import type { Workspace } from "../lib/model";
import { nativeOs, windowMaterial } from "../platform/desktop-bridge";

// The page is transparent over the window's material, so the material
// follows the page's light/dark (styles.css `[data-window-material]`).
const material = windowMaterial();
if (material) document.documentElement.dataset.windowMaterial = material;
// macOS runs the page up under a transparent title bar (lib.rs), so the
// shell keeps the traffic lights' corner clear (styles.css `[data-os]`).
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
  // The generated dark CSS follows system changes through a media query.
  useEffect(() => {
    if (!data) return;
    document.documentElement.dataset.appearance = data.settings.appearance;
    // Background theme (generated/design/themes.css): neutrals only.
    document.documentElement.dataset.theme = data.settings.theme ?? "warm";
    if (material) {
      const { appearance } = data.settings;
      void getCurrentWindow()
        .setTheme(appearance === "system" ? null : appearance)
        .catch(() => undefined);
    }
    document.documentElement.dataset.textSize =
      data.settings.textSize ?? "medium";
    document.body.style.backgroundImage = data.settings.customization
      ?.background
      ? `url("${data.settings.customization.background.replaceAll('"', "%22")}")`
      : "";
    document.getElementById("user-app-css")?.remove();
  }, [
    data?.settings.appearance,
    data?.settings.theme,
    data?.settings.textSize,
    data?.settings.customization,
  ]);
  return ready;
}
