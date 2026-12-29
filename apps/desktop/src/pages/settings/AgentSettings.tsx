import { errorCode, failureText } from "../../api/native-error";
import { Server, ServerOff } from "lucide-react";
import { useMutation } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { desktopBridge } from "../../api/native";
import { queryClient } from "../../api/query-client";
import type {
  AgentClient,
  AgentClientStatus,
  AgentConnection,
} from "../../api/desktop-bridge";
import { useToolStatus } from "../../hooks/use-tool-status";
import { errorText } from "../../lib/error-text";
import { Button, EmptyState, Switch, Text } from "@mantine/core";
import { Disclosure } from "../../components/ui";
import { Row, SettingsGroup, SettingsHeader } from "./parts";
import styles from "./settings.module.scss";

/** Local MCP server for AI agents (see docs/agent-access.md). */
export function AgentSettings({
  data,
  update,
  notify,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
  notify: (message: string) => void;
}) {
  const [connection, setConnection] = useState<AgentConnection>();
  const enabled = data.settings.agentAccess?.enabled === true;
  // Re-read after the setting changes: the native side starts or stops the
  // listener to match it before answering.
  useEffect(() => {
    if (!desktopBridge?.agentConnection) return;
    let active = true;
    setConnection(undefined);
    void desktopBridge
      .agentConnection()
      .then((value) => {
        if (active) setConnection(value);
      })
      .catch((reason: unknown) => {
        if (active)
          setConnection({
            state: "failed",
            failure: { code: errorCode(reason) ?? "internal", detail: "" },
          });
      });
    return () => {
      active = false;
    };
  }, [enabled]);
  const copy = (value: string) =>
    void navigator.clipboard
      .writeText(value)
      .then(() => notify(t("settings.credentialImport.copied")))
      .catch(() => notify(t("settings.otp.copyFailed")));
  const access = data.settings.agentAccess;
  return (
    <>
      <SettingsHeader title="settings.agent.aiAgentAccess" />
      <SettingsGroup>
        <Row
          id="mcp"
          title="settings.agent.allowLocalAgents"
          hint={t("settings.agent.agentsCanReadSchoolData")}
        >
          <Switch
            checked={access?.enabled === true}
            onChange={({ currentTarget: { checked: enabled } }) =>
              update((draft) => {
                draft.settings.agentAccess ??= { enabled: false };
                draft.settings.agentAccess.enabled = enabled;
                return draft;
              })
            }
          />
        </Row>
        {/* LMS writes ride on agent access: Core allows them only with both on. */}
        {access?.enabled && (
          <Row
            id="lms-writes"
            title="settings.agent.allowLmsWrites"
            hint={t("settings.agent.lmsWritesHint")}
          >
            <Switch
              checked={access.lmsWrites === true}
              onChange={({ currentTarget: { checked: lmsWrites } }) =>
                update((draft) => {
                  draft.settings.agentAccess ??= { enabled: false };
                  draft.settings.agentAccess.lmsWrites = lmsWrites;
                  return draft;
                })
              }
            />
          </Row>
        )}
      </SettingsGroup>
      {/* While access is off there is nothing to connect to; the switch says it all. */}
      {access?.enabled && (
        <SettingsGroup
          title="settings.agent.connectAnAgent"
          description={
            connection?.state === "listening"
              ? t("settings.agent.keepTheAppOpen")
              : undefined
          }
        >
          {connection?.state === "listening" ? (
            <>
              <AssistantList notify={notify} />
              <Disclosure
                className={styles.moreOptions}
                label={t("settings.agent.otherAssistants")}
                keepMounted
              >
                <Text size="sm" c="muted" mb="space4">
                  {t("settings.agent.otherAssistantsHint")}
                </Text>
                <Row group titleText={connection.url}>
                  <Button variant="light" onClick={() => copy(connection.url)}>
                    {t("settings.agent.copyURL")}
                  </Button>
                </Row>
                <Row title="settings.agent.accessToken">
                  <Button
                    variant="light"
                    onClick={() => copy(connection.token)}
                  >
                    {t("settings.agent.copyToken")}
                  </Button>
                </Row>
              </Disclosure>
            </>
          ) : (
            <EmptyState
              size="sm"
              icon={connection?.state === "failed" ? <ServerOff /> : <Server />}
              role={connection?.state === "failed" ? "alert" : "status"}
              description={
                connection?.state === "failed"
                  ? `${t("settings.agent.mcpServerIsUnavailable")} ${failureText(connection.failure)}`
                  : t("common.loading")
              }
            />
          )}
        </SettingsGroup>
      )}
    </>
  );
}

const ASSISTANTS: Record<AgentClient, { name: string; done: MessageKey }> = {
  "claude-code": { name: "Claude Code", done: "settings.agent.newSession" },
  codex: { name: "Codex", done: "settings.agent.restart" },
  "claude-desktop": {
    name: "Claude Desktop",
    done: "settings.agent.confirmInClaude",
  },
  cursor: { name: "Cursor", done: "settings.agent.restart" },
};

/** The assistants on this computer, each connected or removed in one click.
 * Read again when the window regains focus: Claude Desktop finishes its
 * install, and removes it, in its own window. */
function AssistantList({ notify }: { notify: (message: string) => void }) {
  const { status, checking, check } = useToolStatus<AgentClientStatus[]>(
    async () => desktopBridge?.agentClients?.(),
  );
  const { mutate: change, isPending: busy } = useMutation(
    {
      mutationFn: async (change: { client: AgentClient; install: boolean }) => {
        if (change.install)
          await desktopBridge?.installAgentClient?.(change.client);
        else await desktopBridge?.removeAgentClient?.(change.client);
      },
      onSuccess: (_, { client, install }) => {
        const { name, done } = ASSISTANTS[client];
        notify(t(install ? done : "settings.agent.removed", { name }));
      },
      onError: (error) => notify(errorText(error)),
      onSettled: () => check(),
    },
    queryClient,
  );
  if (!status?.length)
    return (
      <EmptyState
        size="sm"
        icon={<Server />}
        role="status"
        description={
          checking ? t("common.loading") : t("settings.agent.noneFound")
        }
      />
    );
  return status.map(({ client, installed, removable }) => {
    const fixed = installed && !removable;
    return (
      <Row
        key={client}
        group
        titleText={ASSISTANTS[client].name}
        hint={
          fixed
            ? t("settings.agent.removeInClaude")
            : installed && t("settings.agent.installed")
        }
      >
        {!fixed && (
          <Button
            variant="light"
            disabled={busy}
            onClick={() => change({ client, install: !installed })}
          >
            {installed ? t("common.remove") : t("settings.agent.install")}
          </Button>
        )}
      </Row>
    );
  });
}
