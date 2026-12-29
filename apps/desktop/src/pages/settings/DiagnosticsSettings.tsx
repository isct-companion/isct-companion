import { useEffect, useRef, useState, type UIEvent } from 'react'
import { Button, EmptyState, Group, Paper, Switch, Text } from '@mantine/core'
import { ScrollText } from 'lucide-react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { useSettings } from '@app/stores/settings'
import { notify } from '@app/stores/notifications'
import { t, intlLocale } from '@app/i18n'
import { formatTimestamp } from '@app/lib/civil-date'
import { desktopBridge } from '@app/api/desktop-bridge'
import { applicationLogs } from '@app/platform/application-logs'
import type { ApplicationLog } from '@app/api/desktop-bridge'
import { SettingsGroup, SettingsHeader } from './parts'
import { DataSources } from './DataUpdatesSettings'
import styles from './settings.module.scss'

const LOG_LIMIT = 2000
const ROW_HEIGHT = 48
const SCROLL_BACK_KEYS = ['ArrowUp', 'PageUp', 'Home']

/** Core's log lines as they come, the latest `LOG_LIMIT` of them. */
function useApplicationLogs() {
  const [logs, setLogs] = useState<ApplicationLog[]>([])
  const [failed, setFailed] = useState(false)
  useEffect(
    () =>
      desktopBridge.watchApplicationLogs(
        ({ dropped, entries }) => {
          setFailed(false)
          setLogs((current) =>
            [...(dropped ? [] : current), ...entries].slice(-LOG_LIMIT)
          )
        },
        () => setFailed(true)
      ),
    []
  )
  return { logs, failed }
}

export function DiagnosticsSettings() {
  const { logs, failed } = useApplicationLogs()
  const [follow, setFollow] = useState(true)
  return (
    <>
      <SettingsHeader title="settings.registry.diagnostics" />
      <SettingsGroup
        id="logs"
        title="settings.main.applicationLogs"
        description={t('settings.diagnostics.readOnlyLogsFromThis')}
      >
        <Group gap="space8" justify="space-between" wrap="nowrap" mb="space6">
          <Text size="sm" c="muted">
            {t('settings.diagnostics.countLogEntries', { count: logs.length })}
          </Text>
          <Group gap="space6" justify="flex-end">
            <Switch
              label={t('settings.diagnostics.followLatest')}
              checked={follow}
              onChange={(event) => setFollow(event.currentTarget.checked)}
            />
            <Button variant="subtle" onClick={() => applicationLogs.save(notify.info)}>
              {t('settings.main.saveToFile')}
            </Button>
            <Button variant="subtle" onClick={() => applicationLogs.copy(notify.info)}>
              {t('settings.schoolAccounts.copy')}
            </Button>
          </Group>
        </Group>
        {failed && (
          <Text size="sm" c="danger" role="status" mb="space4">
            {t('settings.diagnostics.applicationLogsAreUnavailable')}
          </Text>
        )}
        <LogList logs={logs} follow={follow} stopFollowing={() => setFollow(false)} />
      </SettingsGroup>
      <SettingsGroup
        id="data-sources"
        title="settings.diagnostics.dataSourceURLs"
        description={t('settings.diagnostics.everyDatasetReadsThePublic')}
      >
        <DataSources />
      </SettingsGroup>
    </>
  )
}

interface LogListProps {
  logs: ApplicationLog[]
  /** Keeps the newest line in view, until the person scrolls back. */
  follow: boolean
  stopFollowing: () => void
}

function LogList({ logs, follow, stopFollowing }: LogListProps) {
  const { locale } = useSettings()
  const viewport = useRef<HTMLDivElement>(null)
  const automaticScroll = useRef(false)
  const rows = useVirtualizer({
    count: logs.length,
    getScrollElement: () => viewport.current,
    getItemKey: (index) => logs[index].id,
    estimateSize: () => ROW_HEIGHT,
    initialRect: { width: 800, height: 420 },
    overscan: 5,
    useFlushSync: false,
  })

  useEffect(() => {
    if (!follow || !logs.length) return
    automaticScroll.current = true
    let release = 0
    const frame = requestAnimationFrame(() => {
      rows.scrollToIndex(logs.length - 1, { align: 'end' })
      release = requestAnimationFrame(() => {
        automaticScroll.current = false
      })
    })
    return () => {
      cancelAnimationFrame(frame)
      cancelAnimationFrame(release)
      automaticScroll.current = false
    }
  }, [follow, logs, rows])

  const onScroll = ({ currentTarget: node }: UIEvent<HTMLElement>) => {
    const left = node.scrollHeight - node.scrollTop - node.clientHeight
    if (!automaticScroll.current && left > ROW_HEIGHT) stopFollowing()
  }

  return (
    <Paper
      withBorder
      className={styles.diagnosticLogs}
      ref={viewport}
      aria-label={t('settings.main.applicationLogs')}
      tabIndex={0}
      onScroll={onScroll}
      onWheel={(event) => {
        if (event.deltaY < 0) stopFollowing()
      }}
      onKeyDown={(event) => {
        if (SCROLL_BACK_KEYS.includes(event.key)) stopFollowing()
      }}
    >
      {!logs.length && (
        <EmptyState
          size="sm"
          icon={<ScrollText />}
          description={t('settings.diagnostics.noLogEntriesYet')}
        />
      )}
      <div
        style={{
          height: rows.getTotalSize(),
          position: 'relative',
          width: '100%',
        }}
      >
        {rows.getVirtualItems().map((row) => {
          const { at, level, target, message } = logs[row.index]
          return (
            <div
              key={row.key}
              ref={rows.measureElement}
              data-index={row.index}
              className={styles.diagnosticLogRow}
              data-level={level}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                transform: `translateY(${row.start}px)`,
              }}
            >
              <Text size="xs" c="muted">
                {formatTimestamp(at, intlLocale(locale)) ?? at} · {level} · {target}
              </Text>
              <span>{message}</span>
            </div>
          )
        })}
      </div>
    </Paper>
  )
}
