import type { MessageKey } from '@app/i18n'

export type CapabilityState = {
  support: 'supported' | 'unsupported' | 'unknown'
  readiness:
    'ready' | 'needs-permission' | 'needs-configuration' | 'temporarily-unavailable'
  reason: MessageKey
}
export type CapabilityId =
  'local-notifications' | 'remote-push' | 'cloud-sync' | 'site-customization'
export type CapabilityRuntime = {
  native?: {
    schoolImport: boolean
    schoolWeb: boolean
    notifications: boolean
    notificationUnavailableReason?: MessageKey | null
    cloudSync: boolean
  }
  noBackendPush: true
}

const permissionReadiness = {
  granted: 'ready',
  denied: 'temporarily-unavailable',
  default: 'needs-permission',
} as const satisfies Record<NotificationPermission, CapabilityState['readiness']>

const notificationState = (
  native: CapabilityRuntime['native'],
  permission: NotificationPermission
): CapabilityState =>
  native?.notifications
    ? {
        support: 'supported',
        readiness: permissionReadiness[permission],
        reason:
          permission === 'denied'
            ? 'capabilities.permissionIsBlockedInSystem'
            : 'capabilities.permissionIsRequestedOnlyWhen',
      }
    : {
        support: 'unsupported',
        readiness: 'temporarily-unavailable',
        reason:
          native?.notificationUnavailableReason ??
          'capabilities.notificationsAreUnavailableInThis',
      }

const cloudReadiness = (available: boolean, configured: boolean) => {
  if (!available) return 'temporarily-unavailable'
  return configured ? 'ready' : 'needs-configuration'
}

export const resolveCapabilities = (
  cloudConfigured = false,
  notificationPermission: NotificationPermission = typeof Notification === 'undefined'
    ? 'denied'
    : Notification.permission,
  runtime?: CapabilityRuntime
): Record<CapabilityId, CapabilityState> => {
  const native = runtime?.native
  const cloudSync = native?.cloudSync === true
  return {
    'local-notifications': notificationState(native, notificationPermission),
    'remote-push': {
      support: 'unsupported',
      readiness: 'needs-configuration',
      reason: 'capabilities.remotePushNeedsAPush',
    },
    'cloud-sync': {
      support: cloudSync ? 'supported' : 'unknown',
      readiness: cloudReadiness(cloudSync, cloudConfigured),
      reason: cloudConfigured
        ? 'capabilities.oauthSetupIsPresentSign'
        : 'capabilities.addYourOwnGoogleOr',
    },
    'site-customization': native?.schoolWeb
      ? {
          support: 'supported',
          readiness: 'needs-permission',
          reason: 'capabilities.enableScriptsSeparatelyPerTrusted',
        }
      : {
          support: 'unknown',
          readiness: 'temporarily-unavailable',
          reason: 'capabilities.theNativeSchoolWebAdapter',
        },
  }
}
