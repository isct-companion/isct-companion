import { errorCode, failureText } from "../../platform/native-error";
import { Server, ServerOff } from "lucide-react";
import { useEffect, useState } from "react";
import { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { desktopBridge } from "../../platform/native";
import type {
  AgentClient,
  AgentClientStatus,
  AgentConnection,
} from "../../platform/desktop-bridge";
import { useToolStatus } from "../../platform/use-tool-status";
import { errorText } from "../../lib/error-text";
import { EmptyState, UiButton } from "../../components/ui";
import {
  MoreOptions,
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";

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
          <Toggle
            checked={access?.enabled === true}
            onChange={(enabled) =>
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
            <Toggle
              checked={access.lmsWrites === true}
              onChange={(lmsWrites) =>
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
              <MoreOptions label="settings.agent.otherAssistants">
                <p className="groupDescription">
                  {t("settings.agent.otherAssistantsHint")}
                </p>
                <div className="commandLine">
                  <code>{connection.url}</code>
                  <UiButton
                    className="button small"
                    onClick={() => copy(connection.url)}
                  >
                    {t("settings.agent.copyURL")}
                  </UiButton>
                </div>
                <Row title="settings.agent.accessToken">
                  <UiButton
                    className="button small"
                    onClick={() => copy(connection.token)}
                  >
                    {t("settings.agent.copyToken")}
                  </UiButton>
                </Row>
              </MoreOptions>
            </>
          ) : (
            <EmptyState
              compact
              icon={connection?.state === "failed" ? ServerOff : Server}
              role={connection?.state === "failed" ? "alert" : "status"}
            >
              {connection?.state === "failed"
                ? `${t("settings.agent.mcpServerIsUnavailable")} ${failureText(connection.failure)}`
                : t("common.loading")}
            </EmptyState>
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
  const [busy, setBusy] = useState<AgentClient>();
  const change = async (client: AgentClient, install: boolean) => {
    const { name, done } = ASSISTANTS[client];
    setBusy(client);
    try {
      if (install) await desktopBridge?.installAgentClient?.(client);
      else await desktopBridge?.removeAgentClient?.(client);
      notify(t(install ? done : "settings.agent.removed", { name }));
    } catch (error) {
      notify(errorText(error));
    }
    await check();
    setBusy(undefined);
  };
  if (!status?.length)
    return (
      <EmptyState compact icon={Server} role="status">
        {checking ? t("common.loading") : t("settings.agent.noneFound")}
      </EmptyState>
    );
  return status.map(({ client, installed }) => {
    // Only Claude takes an extension out again.
    const fixed = installed && client === "claude-desktop";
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
          <UiButton
            className="button small"
            disabled={busy !== undefined}
            onClick={() => void change(client, !installed)}
          >
            {installed ? t("common.remove") : t("settings.agent.install")}
          </UiButton>
        )}
      </Row>
    );
  });
}
