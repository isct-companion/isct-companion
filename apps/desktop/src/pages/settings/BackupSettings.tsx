import { useEffect, useState } from "react";
import {
  ErrorBanner,
  FileButton,
  UiButton,
  UiInput,
} from "../../components/ui";
import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { errorText } from "../../lib/error-text";
import { desktopBridge } from "../../platform/native";
import { saveExportFile } from "../../platform/save-export";
import { workspaceActions } from "../../store/workspace";
import { resolveCapabilities } from "../../platform/capabilities";
import type {
  CloudSyncProvider,
  CloudSyncHistoryEntry,
  CloudSyncState,
} from "../../platform/desktop-bridge";
import { confirmAction } from "../../components/confirm";
import {
  Choice,
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";
import { CREDENTIAL_PASSWORD_LENGTH } from "../../generated/persistence";
import { formatDay } from "../../lib/civil-date";
import { useScheduleQuery } from "../../platform/core-query";
import type { Preferences } from "../../generated/persistence";
import { ResetSettings } from "./ResetSettings";
import { SyncConflicts } from "./SyncConflicts";

const providerName: Record<CloudSyncProvider, string> = {
  icloud: "iCloud",
  "google-drive": "Google Drive",
};

/**
 * Sync runs on its own (slotledger approach/cloud-upload-queue): this page only chooses the
 * services and offers confirmed cloud versions to restore.
 */
export function BackupSettings({
  data,
  caps,
  notify,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
}) {
  const locale = data.settings.locale;
  const [sync, setSync] = useState<CloudSyncState | null>(null);
  const [syncError, setSyncError] = useState<string>();
  const [failure, setFailure] = useState<{
    message: string;
    retry: () => void;
  }>();
  const [busy, setBusy] = useState(false);
  const [showOlder, setShowOlder] = useState(false);
  const onConflict =
    useScheduleQuery<Preferences>({ kind: "preferences" }).value
      ?.syncConflicts === "ask"
      ? "ask"
      : "latest";
  const bridge = desktopBridge;
  const syncAvailable =
    caps["cloud-sync"].support === "supported" &&
    Boolean(bridge?.cloudSyncState);

  useEffect(() => {
    if (!syncAvailable || !bridge?.cloudSyncState) return;
    let disposed = false;
    void bridge
      .cloudSyncState()
      .then((state) => {
        if (!disposed) setSync(state);
      })
      .catch((error) => {
        if (!disposed)
          setSyncError(
            errorText(error) ?? t("settings.backup.syncIsUnavailable"),
          );
      });
    const stop = bridge.onCloudSyncState?.((state) => {
      if (!disposed) setSync(state);
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [syncAvailable, bridge]);

  const when = (iso: string) => formatDay(iso, locale, { time: true });
  const run = async (failure: MessageKey, action: () => Promise<void>) => {
    try {
      setFailure(undefined);
      setBusy(true);
      await action();
    } catch (error) {
      setFailure({
        message: errorText(error) ?? t(failure),
        retry: () => void run(failure, action),
      });
    } finally {
      setBusy(false);
    }
  };
  const setProvider = (provider: CloudSyncProvider, enabled: boolean) =>
    run("settings.backup.couldNotChangeSync", async () => {
      const next = await bridge?.setCloudSyncProvider?.(provider, enabled);
      if (next) setSync(next);
    });
  const setAutomatic = (automatic: boolean) =>
    run("settings.backup.couldNotChangeSync", async () => {
      const next = await bridge?.setCloudSyncAutomatic?.(automatic);
      if (next) setSync(next);
    });
  const syncNow = (direction: "upload" | "pull") =>
    run("settings.backup.couldNotSync", async () => {
      const next = await bridge?.syncCloudNow?.(direction);
      if (next) setSync(next);
    });
  const restoreVersion = (
    version: Pick<CloudSyncHistoryEntry, "id" | "savedAt">,
  ) =>
    run("settings.backup.couldNotRestore", async () => {
      if (
        !(await confirmAction(
          restoreWarning(
            t("settings.backup.restoreTheVersionFromDate", {
              date: when(version.savedAt),
            }),
          ),
          t("common.restore"),
        ))
      )
        return;
      const next = await bridge?.restoreCloudVersion?.(version.id);
      if (next) setSync(next);
      await workspaceActions.refreshSchool();
      notify(t("settings.backup.restoredTheEarlierVersion"));
    });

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
    setFailure(undefined);
    try {
      await workspaceActions.importData(await file.text());
      notify(t("settings.backup.backupRestored"));
    } catch (error) {
      setFailure({
        message: t("settings.backup.importFailedReason", {
          reason: errorText(error) ?? t("common.unknownError"),
        }),
        retry: () => void importFile(file),
      });
    }
  };
  const providers = sync?.providers ?? [];
  const enabled = providers.filter((item) => item.enabled);
  // Keychain sync only helps once iCloud itself works on this device.
  const icloud = enabled.some(
    (item) => item.provider === "icloud" && !item.error,
  );
  const drive = enabled.some((item) => item.provider === "google-drive");
  const pending =
    sync?.tasks?.filter((task) =>
      task.deliveries.some((d) => d.status !== "completed"),
    ) ?? [];
  const upToDate =
    enabled.length > 0 &&
    pending.length === 0 &&
    Boolean(sync?.localVersion) &&
    enabled.every((p) => p.syncedVersion === sync?.localVersion);
  // A restore is the newest edit. What this device has not uploaded is in no
  // cloud version, so restoring over it cannot be undone from the list.
  const restoreWarning = (message: string) =>
    upToDate ? message : `${message} ${t("settings.backup.restoreIsFinal")}`;
  // Core merges the clouds' copies and thins them (cloud_sync::history).
  const history = sync?.history ?? [];
  const olderCount = history.filter((version) => version.older).length;
  const needsAttention = enabled.some((item) => item.error);
  const lastSynced = enabled
    .map((item) => item.lastSyncedAt)
    .filter((value): value is string => Boolean(value))
    .sort()
    .at(-1);

  return (
    <>
      <SettingsHeader title="settings.main.backup" />
      {failure && (
        <ErrorBanner onRetry={busy ? undefined : failure.retry}>
          {failure.message}
        </ErrorBanner>
      )}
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
          >
            <span />
          </Row>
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
            <Toggle
              checked={sync?.automatic ?? false}
              disabled={busy || !sync}
              onChange={(value) => void setAutomatic(value)}
            />
          </Row>
        )}
        {providers.map((item) => (
          <Row
            key={item.provider}
            id={item.provider === "google-drive" ? "cloud" : "icloud"}
            titleText={providerName[item.provider]}
            hint={
              !item.enabled ? undefined : item.error ? (
                <span>
                  <span className="danger">
                    {t("settings.backup.couldNotUpdateThisCloud")}
                  </span>
                  <br />
                  {/* The provider's own reason (signed out, another workspace,
                      offline): without it every failure looks the same. */}
                  {item.error}
                  {item.lastSyncedAt && (
                    <>
                      <br />
                      {t("settings.backup.lastSyncedDate", {
                        date: when(item.lastSyncedAt),
                      })}
                    </>
                  )}
                </span>
              ) : item.lastSyncedAt ? (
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
            <Toggle
              checked={item.enabled}
              disabled={busy}
              onChange={(value) => void setProvider(item.provider, value)}
            />
          </Row>
        ))}
        {enabled.length > 0 && (
          <Row id="sync-conflicts" group title="settings.backup.onConflict">
            <Choice
              value={onConflict}
              disabled={busy}
              options={[
                {
                  value: "latest",
                  label: t("settings.backup.onConflictLatest"),
                },
                { value: "ask", label: t("settings.backup.onConflictAsk") },
              ]}
              onChange={(value) =>
                void run("settings.backup.couldNotChangeSync", () =>
                  workspaceActions
                    .mutate({
                      kind: "setPreferences",
                      changes: [{ name: "syncConflicts", value }],
                    })
                    .then(() => undefined),
                )
              }
            />
          </Row>
        )}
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
            <div className="actions">
              <UiButton
                className="textButton"
                disabled={busy || sync?.syncing}
                onClick={() => void syncNow("upload")}
              >
                {t("settings.backup.upload")}
              </UiButton>
              <UiButton
                className="textButton"
                disabled={busy || sync?.syncing}
                onClick={() => void syncNow("pull")}
              >
                {t("settings.backup.pull")}
              </UiButton>
            </div>
          </Row>
        )}
      </SettingsGroup>
      <SyncConflicts locale={locale} notify={notify} />
      {history.length > 0 && (
        <SettingsGroup
          title="settings.backup.earlierVersions"
          footer={t("settings.backup.historyKeepsRecentDailyWeekly")}
        >
          {(showOlder
            ? history
            : history.filter((version) => !version.older)
          ).map((version) => (
            <Row
              key={version.id}
              group
              titleText={when(version.savedAt)}
              hint={[
                version.device,
                version.providers.map((p) => providerName[p]).join(" / "),
              ].join(" · ")}
            >
              <div className="actions">
                <UiButton
                  className="button small"
                  disabled={busy || sync?.syncing}
                  onClick={() => void restoreVersion(version)}
                >
                  {t("common.restore")}
                </UiButton>
              </div>
            </Row>
          ))}
          {olderCount > 0 && !showOlder && (
            <div className="actions">
              <UiButton
                className="textButton"
                onClick={() => setShowOlder(true)}
              >
                {t("settings.backup.showOlderVersions", { count: olderCount })}
              </UiButton>
            </div>
          )}
        </SettingsGroup>
      )}
      {(icloud || drive) && (
        <SettingsGroup title="settings.backup.loginCredentials">
          {icloud && (
            <Row
              id="credential-keychain"
              group
              title="settings.backup.icloudKeychain"
            >
              <small className="muted">
                {t("settings.backup.schoolLoginsSyncWithICloud")}
              </small>
            </Row>
          )}
          {drive && <DriveCredentialSync notify={notify} />}
        </SettingsGroup>
      )}
      <SettingsGroup>
        <Row id="file" group title="settings.backup.backupFile">
          <div className="actions">
            <UiButton
              className="button small"
              onClick={() => void exportWorkspace()}
            >
              {t("settings.backup.export")}
            </UiButton>
            <FileButton
              accept="application/json,.json"
              onChange={(file) => {
                if (file) void importFile(file);
              }}
            >
              {(props) => (
                <UiButton {...props} className="button small">
                  {t("settings.backup.import")}
                </UiButton>
              )}
            </FileButton>
          </div>
        </Row>
      </SettingsGroup>
      <ResetSettings
        locale={locale}
        cloudProviders={enabled.map((item) => item.provider)}
        notify={notify}
      />
    </>
  );
}

/** School logins in an encrypted Drive file. Core decides whether a password
 * restores the backup or encrypts a new one, and keeps it only on success. */
function DriveCredentialSync({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const [configured, setConfigured] = useState(false);
  const [backupExists, setBackupExists] = useState<boolean | null>(null);
  // Password fields show only while setting up, changing or restoring.
  const [editing, setEditing] = useState(false);
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const length = Array.from(password).length;
  const matches = password === confirmPassword;
  const restoring = !configured && backupExists === true;
  const showFields = editing || restoring;

  useEffect(() => {
    const bridge = desktopBridge;
    if (!bridge) return;
    let disposed = false;
    void bridge
      .cloudCredentialSyncStatus()
      .then((value) => {
        if (!disposed) setConfigured(value);
      })
      .catch(() => undefined);
    void bridge
      .cloudCredentialBackupStatus()
      .then((value) => {
        if (!disposed) setBackupExists(value);
      })
      .catch(() => {
        if (!disposed) setBackupExists(null);
      });
    return () => {
      disposed = true;
    };
  }, []);

  const reset = () => {
    setPassword("");
    setConfirmPassword("");
    setEditing(false);
  };
  const run = async (failure: MessageKey, action: () => Promise<void>) => {
    try {
      setBusy(true);
      await action();
    } catch (error) {
      notify(errorText(error) ?? t(failure));
    } finally {
      setBusy(false);
    }
  };
  const save = () =>
    run("settings.backup.couldNotEnableCredentialSync", async () => {
      await desktopBridge!.enableCloudCredentialSync(password);
      reset();
      setConfigured(true);
      setBackupExists(true);
      notify(t("settings.backup.loginCredentialsHaveBeenSynced"));
    });
  const turnOff = () =>
    run("settings.backup.couldNotDisableCredentialSync", async () => {
      if (
        !(await confirmAction(
          t("settings.backup.turnOffCredentialSyncConfirm"),
          t("settings.backup.turnOff"),
        ))
      )
        return;
      await desktopBridge!.clearCloudCredentialSyncPassword();
      reset();
      setConfigured(false);
      // Only this device's key is removed; the Drive file stays unlockable.
      setBackupExists(true);
      notify(t("settings.backup.loginCredentialSyncIsDisabled"));
    });

  const title: MessageKey = configured
    ? "settings.backup.loginCredentialSync"
    : restoring
      ? "settings.backup.restoreLoginCredentials"
      : "settings.backup.loginCredentialSync";
  const hint: MessageKey =
    backupExists === null && !configured
      ? "settings.backup.checkingGoogleDrive"
      : configured
        ? editing
          ? "settings.backup.chooseANewPassword"
          : "settings.extensions.on"
        : restoring
          ? "settings.backup.enterThePasswordSetOn"
          : editing
            ? "settings.backup.chooseAPassword"
            : "settings.main.off";
  // A backup opens with whatever password made it, which earlier versions
  // allowed shorter; only a new password meets the length Core requires.
  const valid = restoring
    ? length > 0
    : length >= CREDENTIAL_PASSWORD_LENGTH.min &&
      length <= CREDENTIAL_PASSWORD_LENGTH.max &&
      Boolean(confirmPassword) &&
      matches;

  return (
    <>
      <Row
        id="credential-sync"
        group
        title={title}
        hint={t(hint, CREDENTIAL_PASSWORD_LENGTH)}
      >
        {/* A form, so Enter in a password field saves. */}
        <form
          className="actions"
          onSubmit={(event) => {
            event.preventDefault();
            if (!busy && valid) void save();
          }}
        >
          {showFields && (
            <>
              <UiInput
                type="password"
                value={password}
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
                onChange={(event) => setPassword(event.currentTarget.value)}
              />
              {!restoring && (
                <UiInput
                  type="password"
                  value={confirmPassword}
                  minLength={CREDENTIAL_PASSWORD_LENGTH.min}
                  autoComplete="new-password"
                  placeholder={t("settings.backup.confirmPassword")}
                  aria-label={t(
                    "settings.backup.confirmCredentialEncryptionPassword",
                  )}
                  disabled={busy}
                  onChange={(event) =>
                    setConfirmPassword(event.currentTarget.value)
                  }
                />
              )}
              {/* Cancel left, the primary action right. */}
              {editing && (
                <UiButton
                  className="textButton"
                  disabled={busy}
                  onClick={reset}
                >
                  {t("common.cancel")}
                </UiButton>
              )}
              <UiButton
                type="submit"
                className="button small primary"
                disabled={busy || !valid}
              >
                {t(
                  restoring
                    ? "common.restore"
                    : configured
                      ? "common.save"
                      : "settings.backup.turnOn",
                )}
              </UiButton>
            </>
          )}
          {!showFields && backupExists !== null && !configured && (
            <UiButton
              className="button small"
              disabled={busy}
              onClick={() => setEditing(true)}
            >
              {t("settings.backup.setUp")}
            </UiButton>
          )}
          {!showFields && configured && (
            <>
              <UiButton
                className="textButton"
                disabled={busy}
                onClick={() => setEditing(true)}
              >
                {t("settings.backup.changePassword")}
              </UiButton>
              <UiButton
                className="textButton"
                disabled={busy}
                onClick={() => void turnOff()}
              >
                {t("settings.backup.turnOff")}
              </UiButton>
            </>
          )}
        </form>
      </Row>
      {showFields && !restoring && confirmPassword && !matches && (
        <div className="alert" role="alert">
          {t("settings.backup.theTwoPasswordsDoNot")}
        </div>
      )}
      {showFields && (
        <div className="alert" role="note">
          {t("settings.backup.encryptedWithThisPasswordBefore")}
        </div>
      )}
    </>
  );
}
