import { formatDay } from "../../lib/civil-date";
import { workspaceActions } from "../../store/workspace";
import { notify as appNotify } from "../../components/notifications/notify";
import { Fragment, useState, type FormEvent, type ReactNode } from "react";
import { refresh } from "../../platform/sync-intents";
import { useSync } from "../../store/sync";
import { networkHint, runsFor } from "../../platform/sync";
import { labelText } from "../../lib/sync-text";
import { t, type MessageKey } from "../../i18n";
import type { Subscription, Workspace } from "../../lib/model";
import { UiButton, UiInput } from "../../components/ui";
import {
  Row,
  SettingsGroup,
  SettingsHeader,
  Toggle,
} from "../../components/forms";
import {
  PUBLIC_DATA_INDEX,
  REFERENCE_KINDS,
} from "../../generated/persistence";
import type { Platform } from "../../platform/capabilities";
import { subscriptionRow, useSubscriptionViews } from "./subscription-status";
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

/** Official reference data from the public Isct-Data repository. */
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
  // Core's planner decides whether the check runs now or waits for Wi-Fi.
  const busy = runsFor(sync, ["reference"]).some((run) => !run.held);
  const references = sync.sources.find(
    (source) => source.source === "references",
  );
  const waitingForWifi = references?.held?.kind === "cellular";
  // A computer has no mobile data plan: the switch only matters on a metered
  // link (a phone's hotspot), so it shows only there.
  const metered = waitingForWifi || networkHint() === "cellular";
  // When the reference data was last read in full (Core's freshness).
  const lastChecked = references?.lastUpdated;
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
            {lastChecked
              ? t("settings.dataUpdates.lastCheckedDate", {
                  date: formatDay(lastChecked, locale, {
                    time: true,
                  }),
                })
              : t("settings.dataUpdates.notCheckedYet")}
            {" · "}
            <ExternalLink href="https://github.com/isct-companion/Isct-Data">
              isct-companion/Isct-Data
              <ExternalCue />
            </ExternalLink>
          </>
        }
      >
        {REFERENCE_KINDS.map((kind) => {
          const definition = DATASETS[kind];
          const view = subscriptions.value?.[kind];
          const year = view?.year;
          const state = view?.state ?? { state: "pending" as const };
          const hint =
            state.state === "off"
              ? t("settings.main.off")
              : state.state === "no-year"
                ? t("settings.dataUpdates.setTheYearYouStarted")
                : state.state === "error"
                  ? labelText(state.reason)
                  : state.state === "current"
                    ? `${definition.follows === "admission" ? t("settings.dataUpdates.yearEntry", { year }) : t("timetable.academicYear", { year })} · ${t("syncStatus.updatedDate", { date: formatDay(state.fetchedAt, locale) })}`
                    : `${definition.follows === "admission" ? t("settings.dataUpdates.yearEntry", { year }) : t("timetable.academicYear", { year })} · ${t("settings.dataUpdates.waitingForTheNextCheck")}`;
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
          <Row
            id="cellular"
            title="settings.main.updateOnCellularData"
            hint={
              waitingForWifi
                ? t("settings.dataUpdates.pausedUntilWiFiIs")
                : undefined
            }
          >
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

/** Developer option: where each dataset reads its index from. */
export function DataSourceUrls({ data }: { data: Workspace }) {
  const [urls, setUrls] = useState<Record<string, string>>({});
  // Fields whose last Save was refused, so the reason shows beside them.
  const [invalid, setInvalid] = useState<ReadonlySet<string>>(new Set());
  const [saving, setSaving] = useState(false);
  // Where each file was last read from is Core's freshness of its key.
  const views = useSubscriptionViews().value;
  const current = (kind: Subscription["kind"]) => {
    const row = subscriptionRow(data, kind);
    return row?.url.startsWith("https://") ? row.url : PUBLIC_DATA_INDEX;
  };
  const changed = REFERENCE_KINDS.filter(
    (kind) => urls[kind] !== undefined && urls[kind] !== current(kind),
  );
  // One explicit Save, as the academic profile above it: an address that
  // is not https stays in its field with the reason instead of rolling back.
  const save = async (event: FormEvent) => {
    event.preventDefault();
    const refused = changed.filter(
      (kind) => !urls[kind]!.startsWith("https://"),
    );
    setInvalid(new Set(refused));
    if (refused.length || saving) return;
    setSaving(true);
    try {
      for (const kind of changed)
        await workspaceActions.mutate({
          kind: "setSubscription",
          subscriptionKind: kind,
          url: urls[kind]!,
        });
      setUrls({});
    } catch (error) {
      appNotify.error(error);
    } finally {
      setSaving(false);
    }
  };
  return (
    <form onSubmit={(event) => void save(event)}>
      {REFERENCE_KINDS.map((kind) => {
        const url = urls[kind] ?? current(kind);
        const refused = invalid.has(kind);
        return (
          <Fragment key={kind}>
            <label className="configField">
              <span>{t(DATASETS[kind].title)}</span>
              <UiInput
                value={url}
                type="url"
                spellCheck={false}
                disabled={saving}
                aria-invalid={refused || undefined}
                onChange={(event) => {
                  const next = event.target.value;
                  setUrls((prior) => ({ ...prior, [kind]: next }));
                  if (refused)
                    setInvalid((prior) => {
                      const rest = new Set(prior);
                      rest.delete(kind);
                      return rest;
                    });
                }}
              />
              {refused && (
                <small className="formError" role="alert">
                  {t("settings.developer.useAnHttpsAddress")}
                </small>
              )}
              {views?.[kind]?.dataUrl && (
                <ExternalLink href={views[kind].dataUrl}>
                  {views[kind].dataUrl}
                  <ExternalCue />
                </ExternalLink>
              )}
            </label>
          </Fragment>
        );
      })}
      <div className="actions end">
        <UiButton
          className="textButton"
          disabled={saving || !Object.keys(urls).length}
          onClick={() => {
            setUrls({});
            setInvalid(new Set());
          }}
        >
          {t("common.cancel")}
        </UiButton>
        <UiButton
          type="submit"
          className="button primary"
          disabled={saving || !changed.length}
        >
          {t("common.save")}
        </UiButton>
      </div>
    </form>
  );
}
