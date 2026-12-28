import type { ResetReport, ResetScope } from "../../generated/persistence";
import {
  Button,
  Checkbox,
  Group,
  List,
  Paper,
  Radio,
  Stack,
  Text,
} from "@mantine/core";
import { invoke } from "../../api/native-error";
import { useEffect, useState } from "react";
import { intlLocale, t, type MessageKey } from "../../i18n";
import { errorText } from "../../lib/error-text";
import { desktopBridge } from "../../api/native";
import type { resolveCapabilities } from "../../api/capabilities";
import { workspaceActions } from "../../stores/workspace";
import { Row, SettingsGroup } from "./parts";
import { confirmAction } from "../../components/confirm";
import { useCloudSync } from "./use-cloud-sync";
import styles from "./settings.module.scss";

type Kind = ResetScope["kind"];
type AfterReset = "restore" | "new-device";

/** What every reset removes; the item keys live under `settings.reset.item`. */
const ITEM_KEYS = {
  schoolData: "settings.reset.item.schoolData",
  catalog: "settings.reset.item.catalog",
  references: "settings.reset.item.references",
  syncRecords: "settings.reset.item.syncRecords",
  lmsToken: "settings.reset.item.lmsToken",
  webSession: "settings.reset.item.webSession",
  downloads: "settings.reset.item.downloads",
  userData: "settings.reset.item.userData",
  settings: "settings.reset.item.settings",
  logins: "settings.reset.item.logins",
  notes: "settings.reset.item.notes",
  courseFolder: "settings.reset.item.courseFolder",
  cloud: "settings.reset.item.cloud",
  logs: "settings.reset.item.logs",
} satisfies Record<string, MessageKey>;
type ResetItem = keyof typeof ITEM_KEYS;
const only = (on: boolean, item: ResetItem): ResetItem[] => (on ? [item] : []);
const SCHOOL_CACHES: ResetItem[] = [
  "schoolData",
  "catalog",
  "references",
  "syncRecords",
  "lmsToken",
];

function formatSize(bytes: number, locale: string) {
  const [value, unit]: [number, string] =
    bytes >= 1e9
      ? [bytes / 1e9, "gigabyte"]
      : bytes >= 1e6
        ? [bytes / 1e6, "megabyte"]
        : [bytes / 1e3, "kilobyte"];
  return new Intl.NumberFormat(intlLocale(locale), {
    style: "unit",
    unit,
    maximumFractionDigits: 1,
  }).format(value);
}

function Items({ title, items }: { title: MessageKey; items: ResetItem[] }) {
  return (
    <div>
      <Text size="sm" fw={600}>
        {t(title)}
      </Text>
      <List size="sm">
        {items.map((item) => (
          <List.Item key={item}>{t(ITEM_KEYS[item])}</List.Item>
        ))}
      </List>
    </div>
  );
}

/**
 * Settings → General → Reset (`docs/data-ownership.md`): clear the school caches and read them
 * again, or return the device to its first-launch state. Each opens a
 * confirmation panel that lists what goes, what stays and about how much
 * space is freed; a full reset needs one more confirmation.
 */
export function ResetSettings({
  locale,
  caps,
  notify,
}: {
  locale: string;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
}) {
  // Providers with cloud sync on; a full reset asks what happens to them.
  const cloudProviders = useCloudSync(caps, notify).enabled.map(
    (item) => item.provider,
  );
  const [open, setOpen] = useState<Kind>();
  const [signOutWeb, setSignOutWeb] = useState(false);
  const [deleteDownloads, setDeleteDownloads] = useState(false);
  const [acknowledged, setAcknowledged] = useState(false);
  const [after, setAfter] = useState<AfterReset>("restore");
  /** `undefined` while estimating, `null` when no estimate is available. */
  const [preview, setPreview] = useState<ResetReport | null>();
  const [resetting, setResetting] = useState(false);
  const cloudOn = cloudProviders.length > 0;

  const scopeOf = (kind: Kind): ResetScope =>
    kind === "everything"
      ? { kind }
      : {
          kind,
          sign_out_web: signOutWeb,
          delete_downloads: deleteDownloads,
        };

  // Signing out frees no space, so only the downloads option re-estimates.
  useEffect(() => {
    if (!open) return;
    let current = true;
    setPreview(undefined);
    const scope: ResetScope =
      open === "everything"
        ? { kind: open }
        : {
            kind: open,
            sign_out_web: false,
            delete_downloads: deleteDownloads,
          };
    invoke<ResetReport>("reset_preview", { scope })
      .then((report) => current && setPreview(report))
      .catch(() => current && setPreview(null));
    return () => {
      current = false;
    };
  }, [open, deleteDownloads]);

  const show = (kind: Kind) => {
    setOpen(kind);
    setSignOutWeb(false);
    setDeleteDownloads(false);
    setAcknowledged(false);
    setAfter("restore");
  };

  const restoreFromCloud = async () => {
    for (const provider of cloudProviders)
      await desktopBridge?.setCloudSyncProvider?.(provider, true);
    await desktopBridge?.syncCloudNow?.("pull");
    await workspaceActions.refreshSchool();
  };

  const reset = async () => {
    if (!open) return;
    const kind = open;
    setResetting(true);
    try {
      await invoke<ResetReport>("reset", { scope: scopeOf(kind) });
      await workspaceActions.refreshSchool();
      setOpen(undefined);
      if (kind === "everything" && cloudOn && after === "restore") {
        try {
          await restoreFromCloud();
        } catch {
          notify(t("settings.reset.full.restoreFailed"));
          return;
        }
      }
      notify(
        t(
          kind === "everything"
            ? "settings.reset.full.done"
            : "settings.reset.caches.done",
        ),
      );
    } catch (error) {
      notify(errorText(error));
    } finally {
      setResetting(false);
    }
  };

  // Signing out or deleting downloads goes past what a cache clear takes, so
  // it asks once more, naming them (as iOS and Android do).
  const confirmReset = async () => {
    const extras =
      open === "school-caches"
        ? [
            ...only(signOutWeb, "webSession"),
            ...only(deleteDownloads, "downloads"),
          ]
        : [];
    if (
      extras.length &&
      !(await confirmAction(
        t("settings.reset.caches.alsoDeletes", {
          items: extras.map((item) => `• ${t(ITEM_KEYS[item])}`).join("\n"),
        }),
        t("settings.reset.caches.confirm"),
        { title: t("settings.reset.caches.title") },
      ))
    )
      return;
    await reset();
  };

  const deletes: ResetItem[] =
    open === "everything"
      ? [...SCHOOL_CACHES, "webSession", "userData", "settings", "logins"]
      : [
          ...SCHOOL_CACHES,
          ...only(signOutWeb, "webSession"),
          ...only(deleteDownloads, "downloads"),
        ];
  const keeps: ResetItem[] =
    open === "everything"
      ? ["courseFolder", "cloud", "logs"]
      : [
          "userData",
          "settings",
          "logins",
          "notes",
          ...only(!signOutWeb, "webSession"),
          ...only(!deleteDownloads, "downloads"),
        ];

  const opener = (kind: Kind, label: MessageKey) => (
    <Button
      variant="light"
      color={kind === "everything" ? "danger" : undefined}
      disabled={resetting || open !== undefined}
      onClick={() => show(kind)}
    >
      {t(resetting && open === kind ? "settings.reset.resetting" : label)}
    </Button>
  );

  const panel = open && (
    <Paper
      withBorder
      className={styles.panel}
      p="space6"
      mt="space3"
      mb="space5"
      role="group"
      aria-label={t(
        open === "everything"
          ? "settings.reset.full.title"
          : "settings.reset.caches.title",
      )}
    >
      <Stack gap="space5">
        <Items title="settings.reset.deletes" items={deletes} />
        <Items title="settings.reset.keeps" items={keeps} />
        <Text size="sm">
          <Text component="span" inherit fw={600}>
            {t("settings.reset.freed")}
          </Text>{" "}
          <span>
            {preview === undefined
              ? t("settings.reset.estimating")
              : preview === null
                ? "–"
                : formatSize(preview.freedBytes, locale)}
          </span>
        </Text>
        {open === "school-caches" && (
          <>
            <Checkbox
              checked={signOutWeb}
              disabled={resetting}
              label={t("settings.reset.caches.signOut")}
              description={t("settings.reset.caches.signOutHint")}
              onChange={({ currentTarget: { checked } }) =>
                setSignOutWeb(checked)
              }
            />
            <Checkbox
              checked={deleteDownloads}
              disabled={resetting}
              label={t("settings.reset.caches.downloads")}
              description={t("settings.reset.caches.downloadsHint")}
              onChange={({ currentTarget: { checked } }) =>
                setDeleteDownloads(checked)
              }
            />
          </>
        )}
        {open === "everything" && cloudOn && (
          <Radio.Group
            label={t("settings.reset.full.cloudQuestion")}
            value={after}
            onChange={(value) => setAfter(value as AfterReset)}
          >
            <Stack gap="space5">
              <Radio
                value="restore"
                disabled={resetting}
                label={t("settings.reset.full.restore")}
                description={t("settings.reset.full.restoreHint")}
              />
              <Radio
                value="new-device"
                disabled={resetting}
                label={t("settings.reset.full.newDevice")}
                description={t("settings.reset.full.newDeviceHint")}
              />
            </Stack>
          </Radio.Group>
        )}
        {open === "everything" && (
          <Checkbox
            checked={acknowledged}
            disabled={resetting}
            label={t("settings.reset.full.acknowledge")}
            onChange={({ currentTarget: { checked } }) =>
              setAcknowledged(checked)
            }
          />
        )}
        <Group justify="flex-end" gap="space4">
          <Button
            variant="subtle"
            color="muted"
            disabled={resetting}
            onClick={() => setOpen(undefined)}
          >
            {t("settings.reset.cancel")}
          </Button>
          <Button
            color="danger"
            disabled={resetting || (open === "everything" && !acknowledged)}
            onClick={() => void confirmReset()}
          >
            {t(
              resetting
                ? "settings.reset.resetting"
                : open === "everything"
                  ? "settings.reset.full.confirm"
                  : "settings.reset.caches.confirm",
            )}
          </Button>
        </Group>
      </Stack>
    </Paper>
  );

  return (
    <SettingsGroup title="settings.reset.group" tone="danger">
      <Row
        id="clear-caches"
        group
        title="settings.reset.caches.title"
        hint={t("settings.reset.caches.hint")}
      >
        {opener("school-caches", "settings.reset.caches.open")}
      </Row>
      {open === "school-caches" && panel}
      <Row
        id="full-reset"
        group
        title="settings.reset.full.title"
        hint={t("settings.reset.full.hint")}
      >
        {opener("everything", "settings.reset.full.open")}
      </Row>
      {open === "everything" && panel}
    </SettingsGroup>
  );
}
