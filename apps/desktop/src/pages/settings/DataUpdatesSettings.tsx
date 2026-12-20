import { workspaceActions } from "../../store/workspace";
import { notify as appNotify } from "../../components/notifications/notify";
import { type ReactNode } from "react";
import { refresh } from "../../platform/sync-intents";
import { useSync } from "../../store/sync";
import { dataStatusText } from "../../lib/sync-text";
import { t, type MessageKey } from "../../i18n";
import type { Subscription, Workspace } from "../../lib/model";
import { UiButton } from "../../components/ui";
import {
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";
import { REFERENCE_KINDS } from "../../generated/persistence";
import type { Platform } from "../../platform/capabilities";
import { useSubscriptionViews } from "./subscription-status";
import { ExternalCue, ExternalLink } from "../../components/ExternalLink";

type Update = (f: (d: Workspace) => Workspace) => void;

const DATASETS: Record<
  Subscription["kind"],
  { title: MessageKey; follows: "academic" | "admission" }
> = {
  calendar: {
    title: "settings.academicCalendar.academicCalendar",
    follows: "academic",
  },
  departments: { title: "webRouter.studyGuide", follows: "admission" },
  "important-dates": { title: "today.importantDates", follows: "academic" },
  exams: { title: "settings.dataUpdates.examTimetable", follows: "academic" },
  "class-schedules": {
    title: "settings.dataUpdates.alternatingClassSchedules",
    follows: "academic",
  },
};

/** Official reference data from the public Isct-Data collection. */
export function DataUpdatesSettings({
  data,
  update,
  platform,
  refreshReferences,
  tasks,
}: {
  data: Workspace;
  /** The scheduled tasks, which keep this data and school records fresh. */
  tasks?: ReactNode;
  /** Device preferences. */
  update: Update;
  platform: Platform;
  /** Whether this shell can ask Core to check the reference data now. */
  refreshReferences?: boolean;
}) {
  const sync = useSync();
  const subscriptions = useSubscriptionViews();
  const locale = data.settings.locale;
  const editable = platform === "native-desktop";
  // Core decides each row's one status: the official data as a whole and
  // each dataset (`DataStatus`).
  const references = sync.sources.find(
    (source) => source.source === "references",
  );
  const busy = references?.status.state.kind === "checking";
  // A computer has no mobile data plan: the switch only matters on a metered
  // link (a phone's hotspot), so it shows only while Core holds the check
  // for one. The native side reports the link to Core.
  const state = references?.status.state;
  const metered = state?.kind === "waiting" && state.held.kind === "cellular";
  const checkNow = () => refresh({ kind: "references" });
  return (
    <>
      <SettingsHeader
        title="settings.main.dataUpdates"
        actions={
          refreshReferences && (
            <UiButton
              className="button small"
              disabled={busy}
              onClick={checkNow}
            >
              {busy
                ? t("settings.academicCalendar.checking")
                : t("settings.academicCalendar.checkNow")}
            </UiButton>
          )
        }
      />
      {tasks}
      <SettingsGroup
        title="settings.dataUpdates.officialData"
        footer={
          <>
            {references
              ? dataStatusText(
                  references.status,
                  t("settings.dataUpdates.officialData"),
                  locale,
                )
              : t("settings.dataUpdates.notCheckedYet")}
            {" · "}
            <ExternalLink href="https://isctcomp.app/data/">
              isctcomp.app/data
              <ExternalCue />
            </ExternalLink>
          </>
        }
      >
        {REFERENCE_KINDS.map((kind) => {
          const definition = DATASETS[kind];
          const view = subscriptions.value?.[kind];
          const row = sync.references.find((row) => row.kind === kind);
          const year = row?.year;
          const yearText =
            year == null || row?.status.state.kind === "off"
              ? ""
              : definition.follows === "admission"
                ? t("settings.dataUpdates.yearEntry", { year })
                : t("timetable.academicYear", { year });
          const hint =
            row &&
            [yearText, dataStatusText(row.status, t(definition.title), locale)]
              .filter(Boolean)
              .join(" · ");
          return (
            <Row key={kind} id={kind} title={definition.title} hint={hint}>
              <Toggle
                disabled={!editable || !view}
                checked={view?.enabled ?? true}
                onChange={(enabled) =>
                  void workspaceActions
                    .mutate({
                      kind: "setSubscription",
                      subscriptionKind: kind,
                      enabled,
                    })
                    .catch(appNotify.error)
                }
              />
            </Row>
          );
        })}
      </SettingsGroup>
      {metered && (
        <SettingsGroup>
          <Row id="cellular" title="settings.main.updateOnCellularData">
            <Toggle
              checked={data.settings.subscriptionRefresh.allowCellular}
              onChange={(enabled) =>
                update((draft) => {
                  draft.settings.subscriptionRefresh.allowCellular = enabled;
                  return draft;
                })
              }
            />
          </Row>
        </SettingsGroup>
      )}
      {!editable && (
        <p className="settingsNote">
          {refreshReferences
            ? t("settings.dataUpdates.turnIndividualUpdatesOnOr")
            : t("settings.dataUpdates.dataUpdatesRunInThe")}
        </p>
      )}
    </>
  );
}

/** Developer option: the file each dataset was last read from. Every
 * dataset reads the public Isct-Data index; there is no address to edit. */
export function DataSources() {
  const views = useSubscriptionViews().value;
  return (
    <>
      {REFERENCE_KINDS.map((kind) => {
        const dataUrl = views?.[kind]?.dataUrl;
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
        );
      })}
    </>
  );
}
