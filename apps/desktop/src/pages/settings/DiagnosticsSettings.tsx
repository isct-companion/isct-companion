import { useEffect, useRef, useState } from "react";
import { Button, Switch, Paper, Group } from "@mantine/core";
import { useVirtualizer } from "@tanstack/react-virtual";
import { t, intlLocale } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import type { Workspace } from "../../lib/model";
import { desktopBridge } from "../../api/native";
import { applicationLogs } from "../../platform/application-logs";
import type { ApplicationLog } from "../../api/desktop-bridge";
import { SettingsGroup, SettingsHeader } from "../../components/forms";
import { DataSources } from "./DataUpdatesSettings";
import styles from "./settings.module.scss";

const LOG_LIMIT = 2000;

export function DiagnosticsSettings({
  data,
  notify,
}: {
  data: Workspace;
  notify: (message: string) => void;
}) {
  const [logs, setLogs] = useState<ApplicationLog[]>([]);
  const [error, setError] = useState(false);
  const [follow, setFollow] = useState(true);
  const viewport = useRef<HTMLDivElement>(null);
  const automaticScroll = useRef(false);
  useEffect(
    () =>
      desktopBridge?.watchApplicationLogs?.(
        (snapshot) => {
          setError(false);
          setLogs((current) =>
            [...(snapshot.dropped ? [] : current), ...snapshot.entries].slice(
              -LOG_LIMIT,
            ),
          );
        },
        () => setError(true),
      ),
    [],
  );
  const rows = useVirtualizer({
    count: logs.length,
    getScrollElement: () => viewport.current,
    getItemKey: (index) => logs[index].id,
    estimateSize: () => 48,
    initialRect: { width: 800, height: 420 },
    overscan: 5,
    useFlushSync: false,
  });
  useEffect(() => {
    if (!follow || !logs.length) return;
    automaticScroll.current = true;
    let release = 0;
    const frame = requestAnimationFrame(() => {
      rows.scrollToIndex(logs.length - 1, { align: "end" });
      release = requestAnimationFrame(() => {
        automaticScroll.current = false;
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      cancelAnimationFrame(release);
      automaticScroll.current = false;
    };
  }, [follow, logs, rows]);
  const canExport = applicationLogs.available();
  return (
    <>
      <SettingsHeader title="settings.registry.diagnostics" />
      <SettingsGroup
        title="settings.main.applicationLogs"
        description={t("settings.diagnostics.readOnlyLogsFromThis")}
      >
        <div data-setting="logs">
          <Group gap="space8" justify="space-between" wrap="nowrap" mb="space6">
            <span className={styles.muted}>
              {t("settings.diagnostics.countLogEntries", {
                count: logs.length,
              })}
            </span>
            <Group gap="space6" justify="flex-end">
              <Switch
                label={t("settings.diagnostics.followLatest")}
                checked={follow}
                onChange={(event) => setFollow(event.currentTarget.checked)}
              />
              {canExport && (
                <>
                  <Button
                    variant="subtle"
                    onClick={() => applicationLogs.save(notify)}
                  >
                    {t("settings.main.saveToFile")}
                  </Button>
                  <Button
                    variant="subtle"
                    onClick={() => applicationLogs.copy(notify)}
                  >
                    {t("settings.schoolAccounts.copy")}
                  </Button>
                </>
              )}
            </Group>
          </Group>
          {error && (
            <p role="status" className={styles.danger}>
              {t("settings.diagnostics.applicationLogsAreUnavailable")}
            </p>
          )}
          <Paper
            withBorder
            className={styles.diagnosticLogs}
            ref={viewport}
            aria-label={t("settings.main.applicationLogs")}
            tabIndex={0}
            onScroll={(event) => {
              const node = event.currentTarget;
              if (
                !automaticScroll.current &&
                node.scrollHeight - node.scrollTop - node.clientHeight > 48
              )
                setFollow(false);
            }}
            onWheel={(event) => {
              if (event.deltaY < 0) setFollow(false);
            }}
            onKeyDown={(event) => {
              if (["ArrowUp", "PageUp", "Home"].includes(event.key))
                setFollow(false);
            }}
          >
            {!logs.length && (
              <p className={styles.muted}>
                {t(
                  desktopBridge
                    ? "settings.diagnostics.noLogEntriesYet"
                    : "settings.diagnostics.appLogsAreAvailableIn",
                )}
              </p>
            )}
            <div
              style={{
                height: rows.getTotalSize(),
                position: "relative",
                width: "100%",
              }}
            >
              {rows.getVirtualItems().map((row) => {
                const entry = logs[row.index];
                return (
                  <div
                    key={row.key}
                    ref={rows.measureElement}
                    data-index={row.index}
                    className={styles.diagnosticLogRow}
                    data-level={entry.level}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      transform: `translateY(${row.start}px)`,
                    }}
                  >
                    <span className={styles.diagnosticLogMeta}>
                      {formatTimestamp(
                        entry.at,
                        intlLocale(data.settings.locale),
                      ) ?? entry.at}{" "}
                      · {entry.level} · {entry.target}
                    </span>
                    <span>{entry.message}</span>
                  </div>
                );
              })}
            </div>
          </Paper>
        </div>
      </SettingsGroup>
      <SettingsGroup
        title="settings.diagnostics.dataSourceURLs"
        description={t("settings.diagnostics.everyDatasetReadsThePublic")}
      >
        <div data-setting="data-sources">
          <DataSources />
        </div>
      </SettingsGroup>
    </>
  );
}
