import type { CloudProvider } from "../../generated/persistence";
import { failureText } from "../../api/native-error";
import { useEffect, useState } from "react";
import {
  Button,
  FileButton,
  Group,
  PasswordInput,
  Stack,
  Switch,
  Text,
} from "@mantine/core";
import { useForm } from "@mantine/form";
import { FormActions, Notice } from "../../components/ui";
import {
  SavedPasswordInput,
  useSavedSecret,
} from "../../features/school-account/saved-secret";
import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { errorText } from "../../lib/error-text";
import { desktopBridge } from "../../api/native";
import { saveExportFile } from "../../platform/save-export";
import { workspaceActions } from "../../stores/workspace";
import { resolveCapabilities } from "../../api/capabilities";
import { confirmAction } from "../../components/confirm";
import { LinkRow, Row, SettingsGroup, SettingsHeader } from "./parts";
import {
  CREDENTIAL_PASSWORD_LENGTH,
  type CredentialBackupState,
} from "../../generated/persistence";
import { formatDay } from "../../lib/civil-date";
import { useCloudSync } from "./use-cloud-sync";

export const providerName: Record<CloudProvider, string> = {
  icloud: "iCloud",
  "google-drive": "Google Drive",
};

/**
 * Sync runs on its own (slotledger approach/cloud-upload-queue): this page only chooses the
 * services; `CloudBackups` offers the versions they keep to restore.
 */
export function BackupSettings({
  data,
  caps,
  notify,
  openBackups,
}: {
  data: Workspace;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
  openBackups: () => void;
}) {
  const locale = data.settings.locale;
  const {
    sync,
    syncError,
    syncAvailable,
    busy,
    run,
    enabled,
    upToDate,
    restoreWarning,
  } = useCloudSync(caps, notify);
  const bridge = desktopBridge;
  const when = (iso: string) => formatDay(iso, locale, { time: true });
  const setProvider = (provider: CloudProvider, enabled: boolean) =>
    run(async () => bridge?.setCloudSyncProvider?.(provider, enabled));
  const setAutomatic = (automatic: boolean) =>
    run(async () => bridge?.setCloudSyncAutomatic?.(automatic));
  const syncNow = (direction: "upload" | "pull") =>
    run(async () => bridge?.syncCloudNow?.(direction));

  const exportWorkspace = () =>
    saveExportFile("IsctCompanion.json", workspaceActions.exportData, notify);
  const importFile = async (file: File) => {
    if (
      !(await confirmAction(
        restoreWarning(t("settings.backup.restoreThisFileOnAll")),
        t("common.restore"),
      ))
    )
      return;
    try {
      await workspaceActions.importData(await file.text());
      notify(t("settings.backup.backupRestored"));
    } catch (error) {
      notify(
        t("settings.backup.importFailedReason", {
          reason: errorText(error),
        }),
      );
    }
  };
  const providers = sync?.providers ?? [];
  // Keychain sync only helps once iCloud itself works on this device.
  const icloud = enabled.some(
    (item) => item.provider === "icloud" && !item.failure,
  );
  const drive = enabled.some((item) => item.provider === "google-drive");
  const latest = sync?.history?.[0];
  const needsAttention = enabled.some((item) => item.failure);
  const lastSynced = enabled
    .map((item) => item.lastSyncedAt)
    .filter((value): value is string => Boolean(value))
    .sort()
    .at(-1);

  return (
    <>
      <SettingsHeader title="settings.main.backup" />
      <SettingsGroup
        title="settings.backup.sync"
        footer={
          syncAvailable && sync && !drive
            ? t("settings.backup.loginsWithDrive")
            : undefined
        }
      >
        {(!syncAvailable || syncError) && (
          <Row
            id="cloud"
            group
            title="settings.backup.cloudSync"
            hint={syncError ?? t(caps["cloud-sync"].reason)}
          />
        )}
        {syncAvailable && (
          <Row
            id="sync-automatic"
            title="settings.backup.syncAutomatically"
            hint={
              sync?.automatic
                ? t("settings.backup.pullsOtherDevicesChangesWhen")
                : t("settings.backup.uploadAndPullByHand")
            }
          >
            <Switch
              checked={sync?.automatic ?? false}
              disabled={busy || !sync}
              onChange={(event) => setAutomatic(event.currentTarget.checked)}
            />
          </Row>
        )}
        {providers.map((item) => (
          <Row
            key={item.provider}
            id={item.provider === "google-drive" ? "cloud" : "icloud"}
            titleText={providerName[item.provider]}
            hint={
              item.failure ? (
                <>
                  <Text inherit c="danger">
                    {t("settings.backup.couldNotUpdateThisCloud")}
                  </Text>
                  {/* The provider's own reason (signed out, another workspace,
                      offline): without it every failure looks the same. */}
                  {failureText(item.failure)}
                  {item.lastSyncedAt && (
                    <Text inherit>
                      {t("settings.backup.lastSyncedDate", {
                        date: when(item.lastSyncedAt),
                      })}
                    </Text>
                  )}
                </>
              ) : !item.enabled ? undefined : item.lastSyncedAt ? (
                t("settings.backup.syncedDate", {
                  date: when(item.lastSyncedAt),
                })
              ) : (
                t(
                  sync?.automatic
                    ? "settings.backup.waitingForTheFirstSync"
                    : "settings.backup.notAutomatic",
                )
              )
            }
          >
            <Switch
              checked={item.enabled}
              disabled={busy}
              onChange={(event) =>
                setProvider(item.provider, event.currentTarget.checked)
              }
            />
          </Row>
        ))}
        {enabled.length > 0 && (
          <Row
            id="sync-now"
            group
            title={
              sync?.syncing
                ? "settings.backup.syncing"
                : needsAttention
                  ? "settings.backup.syncNeedsAttention"
                  : upToDate
                    ? "syncStatus.upToDate"
                    : "settings.backup.savedOnThisDevice"
            }
            hint={
              lastSynced
                ? t("settings.backup.lastSyncedDate", {
                    date: when(lastSynced),
                  })
                : undefined
            }
          >
            <Group gap="space4" wrap="nowrap">
              <Button
                variant="subtle"
                disabled={busy || sync?.syncing}
                onClick={() => syncNow("upload")}
              >
                {t("settings.backup.upload")}
              </Button>
              <Button
                variant="subtle"
                disabled={busy || sync?.syncing}
                onClick={() => syncNow("pull")}
              >
                {t("settings.backup.pull")}
              </Button>
            </Group>
          </Row>
        )}
      </SettingsGroup>
      {latest && (
        <SettingsGroup>
          <LinkRow
            id="cloud-backups"
            title="settings.backup.cloudBackups"
            hint={t("settings.backup.latestDate", {
              date: when(latest.savedAt),
            })}
            open={openBackups}
          />
        </SettingsGroup>
      )}
      {(icloud || drive) && (
        <SettingsGroup title="settings.backup.loginCredentials">
          {icloud && (
            <Row
              id="credential-keychain"
              group
              title="settings.backup.icloudKeychain"
              hint={t("settings.backup.schoolLoginsSyncWithICloud")}
            />
          )}
          {drive && <DriveCredentialSync notify={notify} />}
        </SettingsGroup>
      )}
      <SettingsGroup>
        <Row id="file" group title="settings.backup.backupFile">
          <Group gap="space4" wrap="nowrap">
            <Button variant="light" onClick={() => void exportWorkspace()}>
              {t("settings.backup.export")}
            </Button>
            <FileButton
              accept="application/json,.json"
              onChange={(file) => {
                if (file) void importFile(file);
              }}
            >
              {(props) => (
                <Button variant="light" {...props}>
                  {t("settings.backup.import")}
                </Button>
              )}
            </FileButton>
          </Group>
        </Row>
      </SettingsGroup>
    </>
  );
}

const NO_PASSWORDS = { current: "", password: "", confirm: "" };

/** School logins in an encrypted Drive file. Core decides what a password does
 * and keeps it only on success; this shows the state Core reads back. */
function DriveCredentialSync({
  notify,
}: {
  notify: (message: string) => void;
}) {
  /** Null while Drive is being checked, or when it could not be reached. */
  const [state, setState] = useState<CredentialBackupState | null>(null);
  // Password fields show only while setting up, changing or restoring.
  const [editing, setEditing] = useState(false);
  const saved = useSavedSecret("backup-password");
  const restoring = state === "locked";
  const changing = editing && state === "on";
  const showFields = editing || restoring;
  // A backup opens with whatever password made it, which earlier versions
  // allowed shorter; only a new password meets the length Core requires. What
  // is missing keeps the main button off, so no rule needs a message.
  const form = useForm({
    initialValues: NO_PASSWORDS,
    validate: {
      current: (current) => changing && !current,
      password: (password) => {
        const length = Array.from(password).length;
        return restoring
          ? !length
          : length < CREDENTIAL_PASSWORD_LENGTH.min ||
              length > CREDENTIAL_PASSWORD_LENGTH.max;
      },
      confirm: (confirm, { password }) =>
        !restoring && (!confirm || confirm !== password),
    },
  });
  const { password, confirm } = form.values;
  const busy = form.submitting;

  useEffect(() => {
    const bridge = desktopBridge;
    if (!bridge) return;
    let disposed = false;
    void bridge
      .cloudCredentialSyncState()
      .then((value) => {
        if (!disposed) setState(value);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, []);

  const reset = () => {
    saved.hide();
    // Not `form.reset`, which would also end the run that empties them.
    form.setValues(NO_PASSWORDS);
    setEditing(false);
  };
  /** Another device may have changed the password or deleted the copy, so the
   * state is read back after a failure too. */
  const run = async (done: MessageKey, action: () => Promise<unknown>) => {
    form.setSubmitting(true);
    try {
      await action();
      reset();
      notify(t(done));
    } catch (error) {
      notify(errorText(error));
    }
    try {
      const next = await desktopBridge!.cloudCredentialSyncState();
      if (next !== state) reset();
      setState(next);
    } catch {
      // Unreachable: what is shown stays.
    } finally {
      form.setSubmitting(false);
    }
  };
  const save = ({ current, password }: typeof NO_PASSWORDS) =>
    changing
      ? run("settings.backup.passwordChanged", () =>
          desktopBridge!.changeCloudCredentialSyncPassword(current, password),
        )
      : run("settings.backup.loginCredentialsHaveBeenSynced", () =>
          desktopBridge!.enableCloudCredentialSync(password),
        );
  const turnOff = async () => {
    if (
      await confirmAction(
        t("settings.backup.turnOffCredentialSyncConfirm"),
        t("settings.backup.turnOff"),
      )
    )
      // Only this device's key is removed; the Drive file stays unlockable.
      await run("settings.backup.loginCredentialSyncIsDisabled", () =>
        desktopBridge!.clearCloudCredentialSyncPassword(),
      );
  };
  const remove = async () => {
    if (
      await confirmAction(
        t("settings.backup.deleteCredentialsConfirm"),
        t("common.delete"),
      )
    )
      await run("settings.backup.loginCredentialsAreDeleted", () =>
        desktopBridge!.deleteCloudCredentialSync(),
      );
  };

  const hint: MessageKey =
    state === null
      ? "settings.backup.checkingGoogleDrive"
      : restoring
        ? "settings.backup.enterThePasswordSetOn"
        : changing
          ? "settings.backup.chooseANewPassword"
          : editing
            ? "settings.backup.chooseAPassword"
            : state === "on"
              ? "settings.extensions.on"
              : "settings.main.off";
  const deleteButton = (
    <Button
      variant="subtle"
      color="danger"
      disabled={busy}
      onClick={() => void remove()}
    >
      {t("common.delete")}
    </Button>
  );

  return (
    <>
      <Row
        id="credential-sync"
        group
        title={
          restoring
            ? "settings.backup.restoreLoginCredentials"
            : "settings.backup.loginCredentialSync"
        }
        hint={t(hint, CREDENTIAL_PASSWORD_LENGTH)}
      >
        {/* A form, so Enter in a password field saves. */}
        <form onSubmit={form.onSubmit(save)}>
          <Stack gap="space4" w={showFields ? 280 : undefined}>
            {showFields && (
              <>
                {changing && (
                  <PasswordInput
                    {...form.getInputProps("current")}
                    autoComplete="current-password"
                    placeholder={t("settings.backup.currentPassword")}
                    aria-label={t("settings.backup.currentPassword")}
                    disabled={busy}
                  />
                )}
                <PasswordInput
                  {...form.getInputProps("password")}
                  minLength={
                    restoring ? undefined : CREDENTIAL_PASSWORD_LENGTH.min
                  }
                  autoComplete={restoring ? "current-password" : "new-password"}
                  placeholder={t(
                    restoring
                      ? "settings.backup.encryptionPassword"
                      : "settings.backup.newPassword",
                  )}
                  aria-label={t("settings.backup.credentialEncryptionPassword")}
                  disabled={busy}
                />
                {!restoring && (
                  <PasswordInput
                    {...form.getInputProps("confirm")}
                    error={
                      confirm &&
                      confirm !== password &&
                      t("settings.backup.theTwoPasswordsDoNot")
                    }
                    minLength={CREDENTIAL_PASSWORD_LENGTH.min}
                    autoComplete="new-password"
                    placeholder={t("settings.backup.confirmPassword")}
                    aria-label={t(
                      "settings.backup.confirmCredentialEncryptionPassword",
                    )}
                    disabled={busy}
                  />
                )}
                <FormActions
                  busy={busy}
                  // A forgotten password is a reason to delete.
                  start={restoring && deleteButton}
                  onCancel={restoring ? undefined : reset}
                  submit={t(
                    restoring
                      ? "common.restore"
                      : changing
                        ? "common.save"
                        : "settings.backup.turnOn",
                  )}
                  submitProps={{ disabled: !form.isValid() }}
                />
              </>
            )}
            {!showFields && state === "off" && (
              <Button
                variant="light"
                disabled={busy}
                onClick={() => setEditing(true)}
              >
                {t("settings.backup.setUp")}
              </Button>
            )}
            {!showFields && state === "on" && (
              <Group justify="flex-end" gap="space4">
                <Button
                  variant="subtle"
                  disabled={busy}
                  onClick={() => setEditing(true)}
                >
                  {t("settings.backup.changePassword")}
                </Button>
                <Button
                  variant="subtle"
                  disabled={busy}
                  onClick={() => void turnOff()}
                >
                  {t("settings.backup.turnOff")}
                </Button>
                {deleteButton}
              </Group>
            )}
          </Stack>
        </form>
      </Row>
      {!showFields && state === "on" && (
        <Row
          id="credential-sync-password"
          group
          title="settings.backup.encryptionPassword"
        >
          <SavedPasswordInput
            readOnly
            saved={saved}
            kept
            value=""
            autoComplete="off"
            aria-label={t("settings.backup.encryptionPassword")}
          />
        </Row>
      )}
      {showFields && (
        <Notice tone="warn" mt="space5" role="note">
          {t("settings.backup.encryptedWithThisPasswordBefore")}
        </Notice>
      )}
    </>
  );
}
