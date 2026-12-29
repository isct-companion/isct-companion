import type { MessageKey } from "@app/i18n";

export type CapabilityState = {
  support: "supported" | "unsupported" | "unknown";
  readiness:
    | "ready"
    | "needs-permission"
    | "needs-configuration"
    | "temporarily-unavailable";
  reason: MessageKey;
};
export type CapabilityId =
  "local-notifications" | "remote-push" | "cloud-sync" | "site-customization";
export type CapabilityRuntime = {
  native?: {
    schoolImport: boolean;
    schoolWeb: boolean;
    notifications: boolean;
    notificationUnavailableReason?: MessageKey | null;
    cloudSync: boolean;
  };
  noBackendPush: true;
};
export function resolveCapabilities(
  cloudConfigured = false,
  notificationPermission: NotificationPermission = typeof Notification ===
  "undefined"
    ? "denied"
    : Notification.permission,
  runtime?: CapabilityRuntime,
): Record<CapabilityId, CapabilityState> {
  const native = runtime?.native;
  const nativeAvailable = (
    key: keyof NonNullable<CapabilityRuntime["native"]>,
  ) => native?.[key] === true;
  const notifications = nativeAvailable("notifications");
  return {
    "local-notifications": notifications
      ? {
          support: "supported",
          readiness:
            notificationPermission === "granted"
              ? "ready"
              : notificationPermission === "denied"
                ? "temporarily-unavailable"
                : "needs-permission",
          reason:
            notificationPermission === "denied"
              ? "capabilities.permissionIsBlockedInSystem"
              : "capabilities.permissionIsRequestedOnlyWhen",
        }
      : {
          support: "unsupported",
          readiness: "temporarily-unavailable",
          reason:
            native?.notificationUnavailableReason ??
            "capabilities.notificationsAreUnavailableInThis",
        },
    "remote-push": {
      support: "unsupported",
      readiness: "needs-configuration",
      reason: "capabilities.remotePushNeedsAPush",
    },
    "cloud-sync": {
      support: nativeAvailable("cloudSync") ? "supported" : "unknown",
      readiness: !nativeAvailable("cloudSync")
        ? "temporarily-unavailable"
        : cloudConfigured
          ? "ready"
          : "needs-configuration",
      reason: cloudConfigured
        ? "capabilities.oauthSetupIsPresentSign"
        : "capabilities.addYourOwnGoogleOr",
    },
    "site-customization": nativeAvailable("schoolWeb")
      ? {
          support: "supported",
          readiness: "needs-permission",
          reason: "capabilities.enableScriptsSeparatelyPerTrusted",
        }
      : {
          support: "unknown",
          readiness: "temporarily-unavailable",
          reason: "capabilities.theNativeSchoolWebAdapter",
        },
  };
}
