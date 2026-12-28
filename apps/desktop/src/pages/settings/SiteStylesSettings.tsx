import { useEffect, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "../../i18n";
import {
  Button,
  Collapse,
  Group,
  NavLink,
  Stack,
  Switch,
  Text,
  Textarea,
} from "@mantine/core";
import { confirmAction } from "../../components/confirm";
import { Row, SettingsGroup, SettingsHeader } from "./parts";
import { siteName } from "../../lib/school-sites";
import { useScheduleQuery } from "../../api/core-query";
import { desktopBridge } from "../../api/native";
import type {
  Preference,
  SiteStyle,
  SiteStyleSource,
} from "../../generated/persistence";
import styles from "./settings.module.scss";

/** Whether the change was stored; a failure has been reported. */
type Change = (change: Preference) => Promise<boolean>;
const parts = ["css", "js"] as const;

/** The school sites the app restyles, each off until the person turns it on.
 * The editors hold what the pages take, the app's own source until the person
 * saves a version of theirs (Core's `Preference::SiteStyles`). */
export function SiteStylesSettings({ change }: { change: Change }) {
  const siteStyles = useScheduleQuery({ kind: "preferences" }).value
    ?.siteStyles;
  return (
    <>
      <SettingsHeader
        title="settings.siteStyles.title"
        help="settings.siteStyles.help"
      />
      {siteStyles && (
        <SettingsGroup id="sites">
          <Row title="settings.siteStyles.all">
            <Switch
              disabled={!desktopBridge}
              checked={siteStyles.every((style) => style.on)}
              onChange={({ currentTarget: { checked: on } }) =>
                void change({ name: "allSiteStylesOn", on })
              }
            />
          </Row>
          {siteStyles.map((style) => (
            <SiteStyleItem key={style.site} style={style} change={change} />
          ))}
        </SettingsGroup>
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
  const name = t(siteName[site]);
  const [open, setOpen] = useState(false);
  const Glyph = open ? ChevronDown : ChevronRight;
  // Kept here, so folding the editors loses nothing.
  const [draft, setDraft] = useState<Partial<SiteStyleSource>>({});
  return (
    <div className={styles.siteEditor}>
      <Group component="h3" gap="space5" wrap="nowrap">
        <NavLink
          component="button"
          className={styles.rowLink}
          label={name}
          leftSection={<Glyph size={16} aria-hidden />}
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        />
        <Switch
          aria-label={name}
          disabled={!desktopBridge}
          checked={on}
          onChange={({ currentTarget: { checked: next } }) =>
            void change({ name: "siteStylesOn", site, on: next })
          }
        />
      </Group>
      <Collapse expanded={open}>
        <SiteStyleEditor
          site={site}
          name={name}
          edited={edited}
          draft={draft}
          setDraft={setDraft}
          change={change}
        />
      </Collapse>
    </div>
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
  const source = useScheduleQuery({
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
    <Stack gap="space4" pb="space6">
      <Group gap="space4" wrap="nowrap">
        <Text size="sm" c="muted" mr="auto">
          {source && source.kept > 0
            ? t("settings.siteStyles.kept", { count: source.kept })
            : t("settings.siteStyles.own")}
        </Text>
        <Button
          variant="subtle"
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
        </Button>
        <Button
          variant="subtle"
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
        </Button>
      </Group>
      {parts.map((part) => {
        const label = part === "css" ? "CSS" : "JavaScript";
        return (
          <Textarea
            key={part}
            classNames={{ input: styles.siteEditorSource }}
            label={label}
            aria-label={`${name} ${label}`}
            resize="vertical"
            spellCheck={false}
            wrap="off"
            disabled={!source}
            value={draft[part] ?? source?.[part] ?? ""}
            onChange={(event) =>
              setDraft({ ...draft, [part]: event.target.value })
            }
          />
        );
      })}
    </Stack>
  );
}
