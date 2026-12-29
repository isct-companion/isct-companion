import type { ReactNode } from 'react'
import { Button, MultiSelect, Select, Switch } from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { Notice } from '@app/components/ui'
import { t, type MessageKey } from '@app/i18n'
import { attempt, notify } from '@app/stores/notifications'
import { useEditSettings, useSettings, type Settings } from '@app/stores/settings'
import { useSharedRecords } from '@app/stores/shared-records'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import { useSettingsPage } from './settings-page'
import styles from './settings.module.scss'

const HOUR = 60
const DAY = 24 * HOUR

const minutesBefore = (minutes: number) =>
  t('settings.notification.minutesBefore', { minutes })

const leadLabel = (minutes: number) => {
  if (minutes === DAY) return t('settings.notification.oneDayBefore')
  if (minutes % DAY === 0)
    return t('settings.notification.daysBefore', { days: minutes / DAY })
  if (minutes === HOUR) return t('settings.notification.oneHourBefore')
  if (minutes % HOUR === 0)
    return t('settings.notification.hoursBefore', { hours: minutes / HOUR })
  return minutesBefore(minutes)
}

const leadOptions = (minutes: number[], label = leadLabel) =>
  minutes.map((value) => ({ value: String(value), label: label(value) }))

export function NotificationSettings() {
  const settings = useSettings().notifications
  const { edit } = useEditSettings()
  const { classes, exams, assignments } = useSharedRecords().reminderLeadOptions
  const { support, reason } = useSettingsPage().caps['local-notifications']
  const canAsk = support === 'supported'

  const set = (change: Partial<Settings['notifications']>) =>
    edit((draft) => void Object.assign(draft.notifications, change))

  // Asking again returns the system's real answer (and prompts only the first
  // time), so the stored permission follows System Settings.
  const notifyOnceAllowed = async (body: string) => {
    const permission = await desktopBridge.requestNotificationPermission()
    set({ localPermission: permission })
    if (permission === 'granted') {
      await desktopBridge.notify('IsctCompanion', body)
      return true
    }
    if (permission === 'denied') {
      await desktopBridge.openNotificationSettings()
      notify.info(t('settings.notification.allowIsctCompanionNotificationsInSystem'))
    } else notify.info(t('settings.notification.notificationsAreOff'))
    return false
  }
  const allow = () =>
    attempt(notifyOnceAllowed(t('settings.notification.notificationsAreOn')))
  const sendTest = async () => {
    try {
      if (await notifyOnceAllowed(t('settings.notification.thisIsATestNotification')))
        notify.info(t('settings.notification.theSystemAcceptedTheTest'))
    } catch (error) {
      notify.error(error)
    }
  }
  const setAssignmentLeads = (values: string[]) => {
    if (values.length >= assignments.minSelected)
      set({ assignmentLeadMinutes: values.map(Number) })
  }

  return (
    <>
      <SettingsHeader title="common.notifications" />
      {!canAsk && (
        <Notice data-setting="permission" tone="warn" role="status" mb="space6">
          {t(reason)}
        </Notice>
      )}
      {canAsk && settings.localPermission !== 'granted' && (
        <PermissionNotice denied={settings.localPermission === 'denied'} allow={allow} />
      )}
      <SettingsGroup>
        <Row id="classes" title="settings.notification.classReminders">
          <Switch
            checked={settings.classes}
            onChange={(event) => set({ classes: event.currentTarget.checked })}
          />
        </Row>
        {settings.classes && (
          <Suboptions of="settings.notification.classReminders">
            <Row id="class-lead" title="settings.main.remindMe">
              <Select
                value={String(settings.classLeadMinutes)}
                onChange={(value) => set({ classLeadMinutes: Number(value) })}
                data={leadOptions(classes, minutesBefore)}
              />
            </Row>
          </Suboptions>
        )}
        <Row id="exams" title="settings.notification.examReminders">
          <Switch
            checked={settings.exams}
            onChange={(event) => set({ exams: event.currentTarget.checked })}
          />
        </Row>
        {settings.exams && (
          <Suboptions of="settings.notification.examReminders">
            <Row id="exam-lead" title="settings.main.remindMe">
              <Select
                value={String(settings.examLeadMinutes)}
                onChange={(value) => set({ examLeadMinutes: Number(value) })}
                data={leadOptions(exams)}
              />
            </Row>
          </Suboptions>
        )}
        <Row id="assignments" title="settings.notification.assignmentReminders">
          <Switch
            checked={settings.assignments}
            onChange={(event) => set({ assignments: event.currentTarget.checked })}
          />
        </Row>
        {settings.assignments && (
          <Suboptions of="settings.notification.assignmentReminders">
            <Row id="assignment-lead" title="settings.main.remindMe" group>
              <MultiSelect
                aria-label={t('settings.notification.assignmentReminderTimes')}
                value={settings.assignmentLeadMinutes.map(String)}
                data={leadOptions(assignments.presets)}
                maxValues={assignments.maxSelected}
                onChange={setAssignmentLeads}
              />
            </Row>
          </Suboptions>
        )}
        {canAsk && (
          <Row id="test-notification" title="settings.main.testNotification">
            <Button variant="light" onClick={() => void sendTest()}>
              {t('settings.notification.send')}
            </Button>
          </Row>
        )}
      </SettingsGroup>
    </>
  )
}

interface PermissionNoticeProps {
  /** The system blocks them; otherwise it was never asked. */
  denied: boolean
  allow: () => void
}

function PermissionNotice({ denied, allow }: PermissionNoticeProps) {
  return (
    <Notice
      data-setting="permission"
      tone={denied ? 'danger' : 'warn'}
      role="status"
      mb="space6"
      action={
        <Button size="compact-xs" onClick={allow}>
          {t(
            denied
              ? 'settings.notification.openNotificationSettings'
              : 'settings.notification.allowNotifications'
          )}
        </Button>
      }
    >
      {t(
        denied
          ? 'settings.notification.notificationsAreBlockedInSystem'
          : 'settings.notification.notificationsAreOff'
      )}
    </Notice>
  )
}

interface SuboptionsProps {
  /** The switch above, which these only matter with. */
  of: MessageKey
  children: ReactNode
}

function Suboptions({ of, children }: SuboptionsProps) {
  return (
    <div className={styles.settingsSuboptions} role="group" aria-label={t(of)}>
      {children}
    </div>
  )
}
