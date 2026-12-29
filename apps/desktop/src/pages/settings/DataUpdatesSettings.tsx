import { Button, Switch } from '@mantine/core'
import { useEditSettings, useSettings } from '@app/stores/settings'
import { settingsActions } from '@app/stores/settings-actions'
import { attempt } from '@app/stores/notifications'
import { refresh } from '@app/api/sync-intents'
import { useSync } from '@app/stores/sync'
import { datasetStatusText, dataStatusText } from '@app/features/sync/sync-text'
import { t, type MessageKey } from '@app/i18n'
import type { Subscription } from '@app/lib/model'
import { REFERENCE_KINDS, type ReferenceStatus } from '@app/generated/persistence'
import { ExternalCue, ExternalLink } from '@app/components/ExternalLink'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import { useSubscriptionViews } from './subscription-status'

const DATASETS: Record<
  Subscription['kind'],
  { title: MessageKey; follows: 'academic' | 'admission' }
> = {
  calendar: {
    title: 'settings.academicCalendar.academicCalendar',
    follows: 'academic',
  },
  departments: { title: 'webRouter.studyGuide', follows: 'admission' },
  'important-dates': { title: 'today.importantDates', follows: 'academic' },
  exams: { title: 'settings.dataUpdates.examTimetable', follows: 'academic' },
  'class-schedules': {
    title: 'settings.dataUpdates.alternatingClassSchedules',
    follows: 'academic',
  },
}

const YEAR_NAMES = {
  academic: 'timetable.academicYear',
  admission: 'settings.dataUpdates.yearEntry',
} as const

/** Which year a dataset follows and how it stands. */
const datasetHint = (
  kind: Subscription['kind'],
  { year, status }: ReferenceStatus,
  locale: string
) => {
  const { title, follows } = DATASETS[kind]
  const followed = year != null && status.state.kind !== 'off'
  return [
    followed && t(YEAR_NAMES[follows], { year }),
    datasetStatusText(status, t(title), locale),
  ]
    .filter(Boolean)
    .join(' · ')
}

/** Official reference data from the public Isct-Data collection. */
export function DataUpdatesSettings() {
  const { locale, subscriptionRefresh } = useSettings()
  const { edit } = useEditSettings()
  const sync = useSync()
  const subscriptions = useSubscriptionViews().value

  // Core decides each row's one status: the official data as a whole and
  // each dataset (`DataStatus`).
  const references = sync.sources.find((source) => source.source === 'references')
  const state = references?.status.state
  const busy = state?.kind === 'checking'
  // A computer has no mobile data plan: the switch only matters on a metered
  // link (a phone's hotspot), so it shows only while Core holds the check
  // for one. The native side reports the link to Core.
  const metered = state?.kind === 'waiting' && state.held.kind === 'cellular'
  const rows = REFERENCE_KINDS.map((kind) => {
    const reference = sync.references.find((row) => row.kind === kind)
    return {
      kind,
      subscription: subscriptions?.[kind],
      hint: reference && datasetHint(kind, reference, locale),
    }
  })

  const checkNow = () => refresh({ kind: 'references' })
  const setCellular = (allow: boolean) =>
    edit((draft) => {
      draft.subscriptionRefresh.allowCellular = allow
    })

  return (
    <>
      <SettingsHeader
        title="settings.main.dataUpdates"
        actions={
          <Button variant="light" disabled={busy} onClick={checkNow}>
            {busy
              ? t('settings.academicCalendar.checking')
              : t('settings.academicCalendar.checkNow')}
          </Button>
        }
      />
      <SettingsGroup
        title="settings.dataUpdates.officialData"
        description={
          references
            ? dataStatusText(
                references.status,
                t('settings.dataUpdates.officialData'),
                locale
              )
            : t('settings.dataUpdates.notCheckedYet')
        }
        footer={
          <ExternalLink href="https://isctcomp.app/data/">
            isctcomp.app/data
            <ExternalCue />
          </ExternalLink>
        }
      >
        {rows.map(({ kind, subscription, hint }) => (
          <Row key={kind} id={kind} title={DATASETS[kind].title} hint={hint}>
            <Switch
              disabled={!subscription}
              checked={subscription?.enabled ?? true}
              onChange={(event) =>
                attempt(
                  settingsActions.followOfficialData(kind, event.currentTarget.checked)
                )
              }
            />
          </Row>
        ))}
      </SettingsGroup>
      {metered && (
        <SettingsGroup>
          <Row id="cellular" title="settings.main.updateOnCellularData">
            <Switch
              checked={subscriptionRefresh.allowCellular}
              onChange={(event) => setCellular(event.currentTarget.checked)}
            />
          </Row>
        </SettingsGroup>
      )}
    </>
  )
}

/** Diagnostics: the file each dataset was last read from. */
export function DataSources() {
  const views = useSubscriptionViews().value
  return (
    <>
      {REFERENCE_KINDS.map((kind) => {
        const dataUrl = views?.[kind]?.dataUrl
        return (
          <Row key={kind} title={DATASETS[kind].title} group>
            {dataUrl ? (
              <ExternalLink href={dataUrl}>
                {dataUrl}
                <ExternalCue />
              </ExternalLink>
            ) : (
              <span>—</span>
            )}
          </Row>
        )
      })}
    </>
  )
}
