import { Server, ServerOff } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { Button, EmptyState, Switch, Text } from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import type {
  AgentClient,
  AgentClientStatus,
  AgentConnection,
} from '@app/api/desktop-bridge'
import { errorCode, failureText } from '@app/api/native-error'
import { deviceClient } from '@app/api/device-client'
import { Disclosure } from '@app/components/ui'
import { useToolStatus } from '@app/hooks/use-tool-status'
import { t, type MessageKey } from '@app/i18n'
import { notify } from '@app/stores/notifications'
import { useEditSettings, useSettings, type Settings } from '@app/stores/settings'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import styles from './settings.module.scss'

const ASSISTANTS: Record<AgentClient, { name: string; done: MessageKey }> = {
  'claude-code': { name: 'Claude Code', done: 'settings.agent.newSession' },
  codex: { name: 'Codex', done: 'settings.agent.restart' },
  'claude-desktop': {
    name: 'Claude Desktop',
    done: 'settings.agent.confirmInClaude',
  },
  cursor: { name: 'Cursor', done: 'settings.agent.restart' },
}

/** Local MCP server for AI agents (see docs/agent-access.md). */
export function AgentSettings() {
  const { agentAccess } = useSettings()
  const { edit } = useEditSettings()
  const enabled = agentAccess?.enabled === true

  const setAccess = (change: Partial<NonNullable<Settings['agentAccess']>>) =>
    edit((draft) => {
      draft.agentAccess = { enabled: false, ...draft.agentAccess, ...change }
    })

  return (
    <>
      <SettingsHeader title="settings.agent.aiAgentAccess" />
      <SettingsGroup>
        <Row
          id="mcp"
          title="settings.agent.allowLocalAgents"
          hint={t('settings.agent.agentsCanReadSchoolData')}
        >
          <Switch
            checked={enabled}
            onChange={(event) => setAccess({ enabled: event.currentTarget.checked })}
          />
        </Row>
        {/* LMS writes ride on agent access: Core allows them only with both on. */}
        {enabled && (
          <Row
            id="lms-writes"
            title="settings.agent.allowLmsWrites"
            hint={t('settings.agent.lmsWritesHint')}
          >
            <Switch
              checked={agentAccess.lmsWrites === true}
              onChange={(event) => setAccess({ lmsWrites: event.currentTarget.checked })}
            />
          </Row>
        )}
      </SettingsGroup>
      {/* While access is off there is nothing to connect to; the switch says it all. */}
      {enabled && <ConnectAgent />}
    </>
  )
}

/** The running server, read once access is on: the native side starts the
 * listener before it answers. The answer holds the access token, so it stays
 * out of the query cache. */
function useAgentConnection() {
  const [connection, setConnection] = useState<AgentConnection>()
  useEffect(() => {
    let active = true
    setConnection(undefined)
    void desktopBridge
      .agentConnection()
      .catch((reason: unknown): AgentConnection => ({
        state: 'failed',
        failure: { code: errorCode(reason) ?? 'internal', detail: '' },
      }))
      .then((value) => {
        if (active) setConnection(value)
      })
    return () => {
      active = false
    }
  }, [])
  return connection
}

const copyText = (value: string) =>
  void navigator.clipboard.writeText(value).then(
    () => notify.info(t('settings.credentialImport.copied')),
    () => notify.info(t('settings.otp.copyFailed'))
  )

function ConnectAgent() {
  const connection = useAgentConnection()

  if (connection?.state !== 'listening') {
    const failure = connection?.state === 'failed' ? connection.failure : undefined
    return (
      <SettingsGroup title="settings.agent.connectAnAgent">
        <EmptyState
          size="sm"
          icon={failure ? <ServerOff /> : <Server />}
          role={failure ? 'alert' : 'status'}
          description={
            failure
              ? `${t('settings.agent.mcpServerIsUnavailable')} ${failureText(failure)}`
              : t('common.loading')
          }
        />
      </SettingsGroup>
    )
  }

  const { url, token } = connection
  return (
    <SettingsGroup
      title="settings.agent.connectAnAgent"
      description={t('settings.agent.keepTheAppOpen')}
    >
      <AssistantList />
      <Disclosure
        className={styles.moreOptions}
        label={t('settings.agent.otherAssistants')}
        keepMounted
      >
        <Text size="sm" c="muted" mb="space4">
          {t('settings.agent.otherAssistantsHint')}
        </Text>
        <Row group titleText={url}>
          <Button variant="light" onClick={() => copyText(url)}>
            {t('settings.agent.copyURL')}
          </Button>
        </Row>
        <Row title="settings.agent.accessToken">
          <Button variant="light" onClick={() => copyText(token)}>
            {t('settings.agent.copyToken')}
          </Button>
        </Row>
      </Disclosure>
    </SettingsGroup>
  )
}

/** The assistants on this computer, each connected or removed in one click.
 * Read again when the window regains focus: Claude Desktop finishes its
 * install, and removes it, in its own window. */
function AssistantList() {
  const { status, checking, check } = useToolStatus<AgentClientStatus[]>(() =>
    desktopBridge.agentClients()
  )
  const { mutate: change, isPending: busy } = useMutation(
    {
      mutationFn: ({ client, install }: { client: AgentClient; install: boolean }) =>
        install
          ? desktopBridge.installAgentClient(client)
          : desktopBridge.removeAgentClient(client),
      onSuccess: (_, { client, install }) => {
        const { name, done } = ASSISTANTS[client]
        notify.info(t(install ? done : 'settings.agent.removed', { name }))
      },
      onError: (error) => notify.error(error),
      onSettled: () => check(),
    },
    deviceClient
  )

  if (!status?.length)
    return (
      <EmptyState
        size="sm"
        icon={<Server />}
        role="status"
        description={checking ? t('common.loading') : t('settings.agent.noneFound')}
      />
    )
  return status.map(({ client, installed, removable }) => {
    // Only the assistant's own window removes it.
    const fixed = installed && !removable
    return (
      <Row
        key={client}
        group
        titleText={ASSISTANTS[client].name}
        hint={
          installed &&
          t(fixed ? 'settings.agent.removeInClaude' : 'settings.agent.installed')
        }
      >
        {!fixed && (
          <Button
            variant="light"
            disabled={busy}
            onClick={() => change({ client, install: !installed })}
          >
            {installed ? t('common.remove') : t('settings.agent.install')}
          </Button>
        )}
      </Row>
    )
  })
}
