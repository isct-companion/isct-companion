import { workspaceActions } from "../../store/workspace";
import { notify as appNotify } from "../../components/notifications/notify";
import { Fragment, useState, type FormEvent, type ReactNode } from "react";
import { refresh } from "../../platform/sync-intents";
import { useSync } from "../../store/sync";
import { networkHint } from "../../platform/sync";
import { dataStatusText } from "../../lib/sync-text";
import { t, type MessageKey } from "../../i18n";
import type { Subscription, Workspace } from "../../lib/model";
import { UiButton, UiInput } from "../../components/ui";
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
  // Core decides each row's one status: the official data as a whole and
  // each dataset (`DataStatus`).
  const references = sync.sources.find(
    (source) => source.source === "references",
  );
  const busy = references?.status.state.kind === "checking";
  // A computer has no mobile data plan: the switch only matters on a metered
  // link (a phone's hotspot), so it shows only there.
  const state = references?.status.state;
  const metered =
    (state?.kind === "waiting" && state.held.kind === "cellular") ||
    networkHint() === "cellular";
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

/** Developer option: where each dataset reads its index from. */
export function DataSourceUrls() {
  const [urls, setUrls] = useState<Record<string, string>>({});
  // Fields whose last Save was refused, so the reason shows beside them.
  const [invalid, setInvalid] = useState<ReadonlySet<string>>(new Set());
  const [saving, setSaving] = useState(false);
  // Where each file was last read from is Core's freshness of its key.
  const views = useSubscriptionViews().value;
  // The address in use is Core's: a saved one, else the public index.
  const current = (kind: Subscription["kind"]) => views?.[kind]?.url ?? "";
  const changed = REFERENCE_KINDS.filter(
    (kind) => urls[kind] !== undefined && urls[kind] !== current(kind),
  );
  // One explicit Save, as the academic profile above it. Core takes only
  // an https address; one it refuses stays in its field with the reason
  // instead of rolling back.
  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (saving) return;
    setSaving(true);
    const refused: string[] = [];
    try {
      for (const kind of changed) {
        try {
          await workspaceActions.mutate({
            kind: "setSubscription",
            subscriptionKind: kind,
            url: urls[kind]!,
          });
        } catch {
          refused.push(kind);
        }
      }
      setInvalid(new Set(refused));
      setUrls((prior) =>
        Object.fromEntries(
          Object.entries(prior).filter(([kind]) => refused.includes(kind)),
        ),
      );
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
