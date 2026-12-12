import { useEffect, useState } from "react";
import { ChevronRight } from "lucide-react";
import { Accordion } from "radix-ui";
import { t } from "../../i18n";
import { Switch, UiButton, UiTextarea } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { Row, SettingsHeader, Toggle } from "../../components/forms";
import { official } from "../../lib/school-sites";
import { useScheduleQuery } from "../../platform/core-query";
import { desktopBridge } from "../../platform/native";
import type {
  Preference,
  Preferences,
  SiteStyle,
  SiteStyleSource,
} from "../../generated/persistence";

/** Whether the change was stored; a failure has been reported. */
type Change = (change: Preference) => Promise<boolean>;
const parts = ["css", "js"] as const;

/** The school sites the app restyles, each off until the person turns it on.
 * The editors hold what the pages take, the app's own source until the person
 * saves a version of theirs (Core's `Preference::SiteStyles`). */
export function SiteStylesSettings({ change }: { change: Change }) {
  const styles = useScheduleQuery<Preferences>({ kind: "preferences" }).value
    ?.siteStyles;
  return (
    <>
      <SettingsHeader
        title="settings.siteStyles.title"
        help="settings.siteStyles.help"
      />
      {styles && (
        <div className="settingsGroup" data-setting="sites">
          <Row title="settings.siteStyles.all">
            <Toggle
              disabled={!desktopBridge}
              checked={styles.every((style) => style.on)}
              onChange={(on) => void change({ name: "allSiteStylesOn", on })}
            />
          </Row>
          <Accordion.Root type="multiple">
            {styles.map((style) => (
              <SiteStyleItem key={style.site} style={style} change={change} />
            ))}
          </Accordion.Root>
        </div>
      )}
    </>
  );
}

function SiteStyleItem({
  style: { site, on, edited },
  change,
}: {
  style: SiteStyle;
  change: Change;
}) {
  const name = t(official[site].name);
  // Kept here, so folding the editors loses nothing.
  const [draft, setDraft] = useState<Partial<SiteStyleSource>>({});
  return (
    <Accordion.Item className="siteEditor" value={site}>
      <Accordion.Header>
        <Accordion.Trigger className="siteEditorTrigger">
          <ChevronRight size={16} strokeWidth={1.75} aria-hidden />
          {name}
        </Accordion.Trigger>
        <Switch
          aria-label={name}
          disabled={!desktopBridge}
          checked={on}
          onCheckedChange={(next) =>
            void change({ name: "siteStylesOn", site, on: next })
          }
        />
      </Accordion.Header>
      <Accordion.Content className="uiFoldContent">
        <SiteStyleEditor
          site={site}
          name={name}
          edited={edited}
          draft={draft}
          setDraft={setDraft}
          change={change}
        />
      </Accordion.Content>
    </Accordion.Item>
  );
}

function SiteStyleEditor({
  site,
  name,
  edited,
  draft,
  setDraft,
  change,
}: {
  site: SiteStyle["site"];
  name: string;
  edited: boolean;
  draft: Partial<SiteStyleSource>;
  setDraft: (draft: Partial<SiteStyleSource>) => void;
  change: Change;
}) {
  const source = useScheduleQuery<SiteStyleSource>({
    kind: "siteStyleSource",
    site,
  }).value;
  const dirty = parts.some(
    (part) => draft[part] !== undefined && draft[part] !== source?.[part],
  );
  // What was saved has arrived from Core: follow it again.
  useEffect(() => {
    if (source && !dirty && parts.some((part) => draft[part] !== undefined))
      setDraft({});
  }, [source, dirty, draft, setDraft]);
  const save = (css: string, js: string) =>
    change({ name: "siteStyles", site, css, js });
  return (
    <div className="siteEditorBody">
      <div className="siteEditorOwn">
        <p>
          {source && source.kept > 0
            ? t("settings.siteStyles.kept", { count: source.kept })
            : t("settings.siteStyles.own")}
        </p>
        <UiButton
          className="textButton"
          disabled={!edited && !dirty}
          onClick={() =>
            void confirmAction(
              t("settings.siteStyles.resetAsk", { name }),
              t("settings.siteStyles.reset"),
            ).then(async (yes) => {
              if (yes && (await save("", ""))) setDraft({});
            })
          }
        >
          {t("settings.siteStyles.reset")}
        </UiButton>
        <UiButton
          className="textButton"
          disabled={!source || !dirty}
          onClick={async () => {
            if (
              source &&
              (await save(draft.css ?? source.css, draft.js ?? source.js))
            )
              // A blank part is the app's again.
              setDraft(
                Object.fromEntries(
                  parts
                    .filter((part) => draft[part]?.trim())
                    .map((part) => [part, draft[part]]),
                ),
              );
          }}
        >
          {t("common.save")}
        </UiButton>
      </div>
      {parts.map((part) => {
        const label = part === "css" ? "CSS" : "JavaScript";
        return (
          <label key={part}>
            {label}
            <UiTextarea
              aria-label={`${name} ${label}`}
              spellCheck={false}
              wrap="off"
              disabled={!source}
              value={draft[part] ?? source?.[part] ?? ""}
              onChange={(event) =>
                setDraft({ ...draft, [part]: event.target.value })
              }
            />
          </label>
        );
      })}
    </div>
  );
}
