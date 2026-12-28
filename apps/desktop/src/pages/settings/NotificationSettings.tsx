import { errorText } from "../../lib/error-text";
import { Button, MultiSelect, Select, Switch } from "@mantine/core";
import { Notice } from "../../components/ui";
import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { desktopBridge } from "../../api/native";
import { resolveCapabilities } from "../../api/capabilities";
import type { ShellRecords } from "../../api/records";
import { Row, SettingsGroup, SettingsHeader } from "./parts";
import styles from "./settings.module.scss";

export function NotificationSettings({
  data,
  update,
  caps,
  notify,
}: {
  data: ShellRecords;
  update: (f: (d: Workspace) => Workspace) => void;
  caps: ReturnType<typeof resolveCapabilities>;
  notify: (message: string) => void;
}) {
  const settings = data.settings.notifications;
  const leadOptions = data.reminderLeadOptions;
  const assignmentLeads = leadOptions.assignments;
  const leadLabel = (minutes: number) =>
    minutes % 1440 === 0
      ? minutes === 1440
        ? t("settings.notification.oneDayBefore")
        : t("settings.notification.daysBefore", { days: minutes / 1440 })
      : minutes % 60 === 0
        ? minutes === 60
          ? t("settings.notification.oneHourBefore")
          : t("settings.notification.hoursBefore", { hours: minutes / 60 })
        : t("settings.notification.minutesBefore", { minutes });
  const capability = caps["local-notifications"];
  const allowed = settings.localPermission === "granted";
  const canAsk = capability.support === "supported";

  // Asking again returns the system's real answer (and prompts only the first
  // time), so the stored permission follows System Settings.
  const requestPermission = async (
    body = t("settings.notification.notificationsAreOn"),
    confirmDelivery = false,
  ) => {
    if (!desktopBridge || !canAsk) return notify(t(capability.reason));
    try {
      const permission = await desktopBridge.requestNotificationPermission();
      update((draft) => {
        draft.settings.notifications.localPermission = permission;
        return draft;
      });
      if (permission === "granted") {
        await desktopBridge.notify("IsctCompanion", body);
        if (confirmDelivery)
          notify(t("settings.notification.theSystemAcceptedTheTest"));
      } else if (permission === "denied") {
        await desktopBridge.openNotificationSettings();
        notify(
          t("settings.notification.allowIsctCompanionNotificationsInSystem"),
        );
      } else notify(t("settings.notification.notificationsAreOff"));
    } catch (error) {
      notify(errorText(error));
    }
  };

  const set = (
    fn: (notifications: Workspace["settings"]["notifications"]) => void,
  ) =>
    update((draft) => {
      fn(draft.settings.notifications);
      return draft;
    });

  return (
    <>
      <SettingsHeader title="common.notifications" />
      {!canAsk ? (
        <Notice data-setting="permission" tone="warn" role="status" mb="space6">
          {t(capability.reason)}
        </Notice>
      ) : (
        !allowed && (
          <Notice
            data-setting="permission"
            tone={settings.localPermission === "denied" ? "danger" : "warn"}
            role="status"
            mb="space6"
            action={
              <Button
                size="compact-xs"
                onClick={() => void requestPermission()}
              >
                {t(
                  settings.localPermission === "denied"
                    ? "settings.notification.openNotificationSettings"
                    : "settings.notification.allowNotifications",
                )}
              </Button>
            }
          >
            {t(
              settings.localPermission === "denied"
                ? "settings.notification.notificationsAreBlockedInSystem"
                : "settings.notification.notificationsAreOff",
            )}
          </Notice>
        )
      )}
      <SettingsGroup>
        <Row id="classes" title="settings.notification.classReminders">
          <Switch
            checked={settings.classes}
            onChange={({ currentTarget: { checked } }) =>
              set((n) => (n.classes = checked))
            }
          />
        </Row>
        {settings.classes && (
          <div
            className={styles.settingsSuboptions}
            role="group"
            aria-label={t("settings.notification.classReminders")}
          >
            <Row id="class-lead" title="settings.main.remindMe">
              <Select
                value={String(settings.classLeadMinutes)}
                onChange={(value) => {
                  const minutes = Number(value);
                  set((n) => (n.classLeadMinutes = minutes));
                }}
                data={leadOptions.classes.map((minutes) => ({
                  value: String(minutes),
                  label: t("settings.notification.minutesBefore", { minutes }),
                }))}
              />
            </Row>
          </div>
        )}
        <Row id="exams" title="settings.notification.examReminders">
          <Switch
            checked={settings.exams}
            onChange={({ currentTarget: { checked } }) =>
              set((n) => (n.exams = checked))
            }
          />
        </Row>
        {settings.exams && (
          <div
            className={styles.settingsSuboptions}
            role="group"
            aria-label={t("settings.notification.examReminders")}
          >
            <Row id="exam-lead" title="settings.main.remindMe">
              <Select
                value={String(settings.examLeadMinutes)}
                onChange={(value) =>
                  set((n) => (n.examLeadMinutes = Number(value)))
                }
                data={leadOptions.exams.map((minutes) => ({
                  value: String(minutes),
                  label: leadLabel(minutes),
                }))}
              />
            </Row>
          </div>
        )}
        <Row id="assignments" title="settings.notification.assignmentReminders">
          <Switch
            checked={settings.assignments}
            onChange={({ currentTarget: { checked } }) =>
              set((n) => (n.assignments = checked))
            }
          />
        </Row>
        {settings.assignments && (
          <div
            className={styles.settingsSuboptions}
            role="group"
            aria-label={t("settings.notification.assignmentReminders")}
          >
            <Row id="assignment-lead" title="settings.main.remindMe" group>
              <MultiSelect
                aria-label={t("settings.notification.assignmentReminderTimes")}
                value={settings.assignmentLeadMinutes.map(String)}
                data={assignmentLeads.presets.map((minutes) => ({
                  value: String(minutes),
                  label: leadLabel(minutes),
                }))}
                maxValues={assignmentLeads.maxSelected}
                onChange={(values) => {
                  if (values.length < assignmentLeads.minSelected) return;
                  const minutes = values.map(Number);
                  set((n) => (n.assignmentLeadMinutes = minutes));
                }}
              />
            </Row>
          </div>
        )}
        {canAsk && (
          <Row id="test-notification" title="settings.main.testNotification">
            <Button
              variant="light"
              onClick={() =>
                void requestPermission(
                  t("settings.notification.thisIsATestNotification"),
                  true,
                )
              }
            >
              {t("settings.notification.send")}
            </Button>
          </Row>
        )}
      </SettingsGroup>
    </>
  );
}
