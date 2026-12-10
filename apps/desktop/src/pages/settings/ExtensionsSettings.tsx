import { t } from "../../i18n";
import { Switch, UiTextarea } from "../../components/ui";
import { desktopBridge } from "../../platform/native";
import {
  customizationNames,
  type CustomizationSite,
} from "../../lib/school-sites";
import type { Workspace } from "../../lib/model";
import { SettingsGroup, SettingsHeader } from "../../components/forms";

/** Experimental features (slotledger `hwaekz`), each off until the person
 * turns it on: for now, the app's own look for the school sites (Core's
 * `school_browser::presets`) with the person's CSS and JS on top. */
export function ExtensionsSettings({
  data,
  update,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
}) {
  const custom = data.settings.customization!;
  return (
    <>
      <SettingsHeader
        title="settings.experimental.title"
        description="settings.experimental.description"
      />
      <SettingsGroup
        title="settings.extensions.siteStylesScripts"
        description={t("settings.extensions.siteStylesDescription")}
      >
        <div className="extensionList" data-setting="sites">
          {(Object.keys(custom.sites) as CustomizationSite[]).map((site) => {
            const enabled = data.settings.siteConsents?.[site] ?? false;
            return (
              <details className="siteEditor" key={site}>
                <summary>
                  <b>{t(customizationNames[site])}</b>
                  {/* An interactive control inside <summary> does not fold the
                    row, so the switch needs no preventDefault (which would
                    also cancel Radix's own toggle). */}
                  <Switch
                    aria-label={t(customizationNames[site])}
                    disabled={!desktopBridge}
                    checked={enabled}
                    onCheckedChange={(next) =>
                      update((draft) => {
                        draft.settings.siteConsents ??= {
                          portal: false,
                          lms: false,
                          syllabus: false,
                        };
                        draft.settings.siteConsents[site] = next;
                        return draft;
                      })
                    }
                  />
                </summary>
                <div className="siteEditorBody">
                  <label>
                    CSS
                    <UiTextarea
                      aria-label={`${site} CSS`}
                      spellCheck={false}
                      value={custom.sites[site].css}
                      onChange={(event) =>
                        update((d) => {
                          d.settings.customization!.sites[site].css =
                            event.target.value;
                          return d;
                        })
                      }
                    />
                  </label>
                  <label>
                    JavaScript
                    <UiTextarea
                      aria-label={`${site} JavaScript`}
                      spellCheck={false}
                      value={custom.sites[site].js}
                      onChange={(event) =>
                        update((d) => {
                          d.settings.customization!.sites[site].js =
                            event.target.value;
                          return d;
                        })
                      }
                    />
                  </label>
                </div>
              </details>
            );
          })}
        </div>
      </SettingsGroup>
    </>
  );
}
