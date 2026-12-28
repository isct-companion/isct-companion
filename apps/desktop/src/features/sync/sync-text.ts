/** Words for Core's sync snapshot and school sessions. Core sends i18n keys,
 * states and facts; this file names them and decides nothing about what is
 * due or when to sign in. */
import type {
  AccountWait,
  DataStatus,
  RetryPlan,
  RunView,
  SchoolAuthProfile,
  SchoolProfileSession,
  SignInPresentation,
  SyncFailure,
  SyncHeld,
  SyncLabel,
  SyncSnapshot,
} from "../../generated/persistence";
import type { ProgressLine } from "../../api/sync";
import { formatDay, formatJst } from "../../lib/civil-date";
import { wallNow } from "../../lib/clock";
import { lookup, relativeTimeAgo, t, type MessageKey } from "../../i18n";

/** One name per `sync_state::Dataset`. */
const DATASET_NAMES: Record<string, MessageKey> = {
  "lms.enrolment": "syncStatus.dataset.enrolledCourses",
  "lms.deadlines": "syncStatus.dataset.deadlines",
  "lms.course": "syncStatus.dataset.courseContent",
  "lms.assign": "syncStatus.dataset.assignmentStatus",
  "lms.history": "syncStatus.dataset.pastCourses",
  "kyomu.page": "syncStatus.dataset.kyomuPages",
  reference: "syncStatus.dataset.referenceData",
};

const SOURCE_NAMES: Record<string, MessageKey> = {
  lms: "syncStatus.source.lms",
  kyomu: "syncStatus.source.kyomu",
  references: "syncStatus.dataset.referenceData",
  catalog: "syncStatus.dataset.courseCatalog",
};

export const datasetName = (dataset: string) =>
  DATASET_NAMES[dataset] ? t(DATASET_NAMES[dataset]) : dataset;
export const sourceName = (source: string) =>
  SOURCE_NAMES[source] ? t(SOURCE_NAMES[source]) : source;

/** A Core label in the UI language. Core owns these identifier-style keys
 * (`sync.run.reference`), so a key no catalog knows yet falls back to the
 * dataset's own name and a new Core key never shows as an identifier. */
export function labelText(label: SyncLabel, dataset?: string) {
  const text = lookup(label.key, label.args ?? undefined);
  if (text !== undefined) return text;
  if (dataset) return datasetName(dataset);
  const named = Object.values(label.args ?? {}).find(
    (value) => typeof value === "string" && value.trim(),
  );
  return typeof named === "string" ? named : label.key;
}

export const runText = (run: RunView) => {
  const label = labelText(run.label, run.dataset);
  const current = run.current ? labelText(run.current) : "";
  return current ? `${label} · ${current}` : label;
};

const clock = (at: string, locale: string) =>
  formatJst(at, locale, {
    date: Math.abs(Date.parse(at) - wallNow()) > 12 * 3_600_000,
    time: true,
  });

/** What an account's waiting reads wait for. */
function accountWaitText(wait: AccountWait, locale: string) {
  switch (wait.kind) {
    case "person":
      return t("syncStatus.held.person");
    case "paused":
      return t("schoolSession.state.unavailableRetry", {
        time: clock(wait.until, locale),
      });
  }
}

export function heldText(held: SyncHeld, locale: string) {
  switch (held.kind) {
    case "offline":
      return t("syncStatus.waitingForAConnection");
    case "cellular":
      return t("app.waitingForWiFiOn");
    case "power-saver":
      return t("app.pausedWhilePowerSaverIs");
    case "background":
      return t("syncStatus.resumesWhenTheAppIs");
    case "backoff":
      return t("syncStatus.held.retriesAt", {
        time: clock(held.until, locale),
      });
    case "host-paused":
      return t("app.hostIsNotAnsweringRetries", {
        time: clock(held.until, locale),
      });
    case "account":
      return accountWaitText(held.wait, locale);
    case "resetting":
      return t("app.resetting");
    case "prerequisite":
      return t("syncStatus.waitingForTheDataIt");
  }
}

/** "Grades page failed · timed out · retries at 14:05". */
export function failureText(
  dataset: string,
  failure: SyncFailure,
  locale: string,
) {
  return sourceFailureText(datasetName(dataset), failure, locale);
}

export function sourceFailureText(
  name: string,
  failure: SyncFailure,
  locale: string,
) {
  return [
    failure.keysFailed > 1
      ? t("app.datasetCountPartsFailed", {
          dataset: name,
          count: failure.keysFailed,
        })
      : t("app.datasetFailed", { dataset: name }),
    labelText(failure.reason),
    failure.retryAt
      ? t("syncStatus.failure.retriesAt", {
          time: clock(failure.retryAt, locale),
        })
      : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** The one line of a Settings → Data updates row: Core's state of `name`,
 * then the check time of the same records (`DataStatus`). */
export function dataStatusText(
  status: DataStatus,
  name: string,
  locale: string,
) {
  const state = status.state;
  const head = (() => {
    switch (state.kind) {
      case "off":
        return t("settings.main.off");
      case "needs-year":
        return t("settings.dataUpdates.setTheYearYouStarted");
      case "resetting":
        return t("syncStatus.resetting");
      case "checking":
        return t("settings.academicCalendar.checking");
      case "maintenance":
        return [
          t("syncStatus.sourceIsUnderMaintenance", { source: name }),
          state.note,
        ]
          .filter(Boolean)
          .join(" · ");
      case "not-connected":
        return t("common.notConnected");
      case "needs-you":
        return t("syncStatus.held.person");
      case "offline":
        return heldText({ kind: "offline" }, locale);
      case "failed":
        return sourceFailureText(name, state.failure, locale);
      case "waiting":
        return heldText(state.held, locale);
      case "never-checked":
        return t("settings.dataUpdates.notCheckedYet");
      case "current":
        return t("syncStatus.upToDate");
    }
  })();
  // Not followed, or never read: there is no check time to add.
  if (["off", "needs-year", "never-checked"].includes(state.kind)) return head;
  const checked = status.checkedAt
    ? t("settings.dataUpdates.lastCheckedDate", {
        date: formatDay(status.checkedAt, locale, { time: true }),
      })
    : t("settings.dataUpdates.notCheckedYet");
  const changed =
    state.kind === "current" && status.changedAt
      ? t("settings.dataUpdates.changedDate", {
          date: formatDay(status.changedAt, locale),
        })
      : "";
  return [head, checked, changed].filter(Boolean).join(" · ");
}

/** One dataset's line under the official data's own: only what differs from
 * it, so a current dataset says just when its data last changed. */
export function datasetStatusText(
  status: DataStatus,
  name: string,
  locale: string,
) {
  if (status.state.kind !== "current")
    return dataStatusText(status, name, locale);
  return status.changedAt
    ? t("settings.dataUpdates.changedDate", {
        date: formatDay(status.changedAt, locale),
      })
    : "";
}

/** "3 hours ago", "just now", or "never". */
export function ageText(at: string | null, now: string, locale: string) {
  if (!at) return t("common.neverUpdated");
  return relativeTimeAgo(at, now, locale) ?? t("syncStatus.justNow");
}

/** The floating status's one line, kept to what a glance needs: whether the
 * school sites are connected, updating, paused or need the person. `problem`
 * counts failed runs and sources and accounts that wait on the person (or
 * Core's account blocker); ages and run names live in the panel. */
export function statusOverview(
  snapshot: SyncSnapshot,
  line: ProgressLine,
  sessions: (SchoolProfileSession | undefined)[],
  locale: string,
): { kind: "problem" | "held" | "busy" | "idle"; text: string } {
  if (snapshot.resetting) return { kind: "busy", text: t("app.resetting") };
  const flagged =
    snapshot.runs.filter((run) => run.failure).length +
      snapshot.sources.filter((source) => source.failure).length +
      sessions.filter(
        (session) =>
          session?.state === "refused" || session?.state === "needs-web",
      ).length || (snapshot.attention.problem ? 1 : 0);
  if (flagged)
    return {
      kind: "problem",
      text: t("syncStatus.summary.problems", { count: flagged }),
    };
  if (line.kind === "held")
    return { kind: "held", text: heldText(line.held, locale) };
  if (line.kind === "maintenance")
    return {
      kind: "held",
      text: t("syncStatus.sourceIsUnderMaintenance", {
        source: sourceName(line.source),
      }),
    };
  if (line.kind !== "idle")
    return { kind: "busy", text: t("syncStatus.summary.updating") };
  const held = snapshot.sources.find((source) => source.held)?.held;
  if (held) return { kind: "held", text: heldText(held, locale) };
  if (sessions.some((session) => !session || session.state === "signing-in"))
    return { kind: "busy", text: t("app.checkingSession") };
  if (sessions.some((session) => session?.state === "unavailable"))
    return { kind: "held", text: t("schoolSession.state.unavailable") };
  return sessions.some((session) => session?.state === "normal")
    ? { kind: "idle", text: t("schoolSession.state.normal") }
    : { kind: "held", text: t("common.notConnected") };
}

/** The site each account's maintenance pauses. */
const MAINTENANCE_SOURCES: Record<SchoolAuthProfile, MessageKey> = {
  science: "syncStatus.source.lms",
  "tokyo-tech": "syncStatus.source.kyomu",
};

export const timedText = (
  key: string,
  time: string | null | undefined,
  locale: string,
) => lookup(key, time ? { time: clock(time, locale) } : undefined);

export const signInText = (presentation: SignInPresentation, locale: string) =>
  timedText(presentation.stateKey, presentation.time, locale);

export const signInReason = (
  presentation: SignInPresentation,
  locale: string,
) =>
  presentation.reasonKey
    ? timedText(presentation.reasonKey, presentation.time, locale)
    : undefined;

/** Retry while nobody may sign in: shown greyed out, saying when it works. */
export const retryWaitText = (
  presentation: SignInPresentation,
  locale: string,
) =>
  presentation.retryWaits
    ? timedText("schoolSession.retryWhen", presentation.time, locale)
    : undefined;

export function sessionText(session: SchoolProfileSession, locale: string) {
  return signInText(session.presentation, locale);
}

/** The sentences under the label: the reason by kind, what the person can
 * do about it, and the site's maintenance in the school's words. */
export function sessionDetails(
  profile: SchoolAuthProfile,
  session: SchoolProfileSession,
  locale: string,
): string[] {
  const lines: string[] = [];
  const reason = signInReason(session.presentation, locale);
  if (reason) lines.push(reason);
  if (session.refusalUnsaved) lines.push(t("schoolSession.refusalUnsaved"));
  if (session.maintenance)
    lines.push(
      t("schoolSession.maintenance", { site: t(MAINTENANCE_SOURCES[profile]) }),
      ...(session.maintenance.notice ? [session.maintenance.notice] : []),
    );
  return lines;
}

/** What a status menu entry does when chosen. */
export type StatusMenuAction =
  | { kind: "retryAccount"; profile: SchoolAuthProfile }
  | { kind: "retrySync"; plan: RetryPlan }
  | { kind: "refresh" };

/** One line of the school status menu: a fact, a divider or an action. */
export type StatusMenuEntry =
  | { kind: "label"; text: string }
  | { kind: "separator" }
  | { kind: "action"; text: string; action: StatusMenuAction };

/** A failure's diagnostic, quoted on its own line so a person can report
 * what the school answered; placed before the failure so it reads after the
 * Retry in a menu scanned top-down is not needed. */
const failureLines = (failure: SyncFailure): StatusMenuEntry[] =>
  failure.detail ? [{ kind: "label", text: failure.detail }] : [];

/** The full explanation of a failure's reason, after the failure's own line;
 * the Retry it names is that line's action. */
const explanationLines = (failure: SyncFailure): StatusMenuEntry[] => {
  const text = failure.explanation && lookup(failure.explanation);
  return text ? [{ kind: "label", text }] : [];
};

const ACCOUNTS: [SchoolAuthProfile, string][] = [
  ["science", "Science Tokyo"],
  ["tokyo-tech", "Tokyo Tech"],
];

/** The school status menu the rail's dot opens: each account and what it
 * waits on, what Core is doing now, each failure with its Retry, and
 * Refresh. Words only; the shell turns entries into a native menu. */
export function statusMenu(
  snapshot: SyncSnapshot,
  line: ProgressLine,
  sessions: Partial<Record<SchoolAuthProfile, SchoolProfileSession>>,
  locale: string,
  canRefresh: boolean,
): StatusMenuEntry[] {
  const entries: StatusMenuEntry[] = [];
  for (const [profile, name] of ACCOUNTS) {
    const session = sessions[profile];
    const state = session
      ? [
          sessionText(session, locale),
          ...sessionDetails(profile, session, locale),
        ].join(" · ")
      : t("app.checkingSession");
    entries.push({ kind: "label", text: `${name} — ${state}` });
    const wait = session && retryWaitText(session.presentation, locale);
    if (session?.presentation.recovery.includes("retry"))
      entries.push(
        wait
          ? { kind: "label", text: `${wait} · ${name}` }
          : {
              kind: "action",
              text: `${t("common.retry")} · ${name}`,
              action: { kind: "retryAccount", profile },
            },
      );
  }
  const now =
    line.kind === "resetting"
      ? t("app.resetting")
      : line.kind === "bar"
        ? `${runText(line.run)} · ${line.done} / ${line.total}`
        : line.kind === "busy"
          ? runText(line.run)
          : line.kind === "background"
            ? t("app.updatingInTheBackground")
            : line.kind === "held"
              ? heldText(line.held, locale)
              : undefined;
  const failures: StatusMenuEntry[] = [
    ...snapshot.runs.flatMap((run): StatusMenuEntry[] =>
      run.failure
        ? [
            ...failureLines(run.failure),
            run.retry
              ? {
                  kind: "action",
                  text: `${t("common.retry")} · ${failureText(run.dataset, run.failure, locale)}`,
                  action: { kind: "retrySync", plan: run.retry },
                }
              : {
                  kind: "label",
                  text: failureText(run.dataset, run.failure, locale),
                },
            ...explanationLines(run.failure),
          ]
        : [],
    ),
    ...snapshot.sources.flatMap((source): StatusMenuEntry[] => {
      if (!source.failure) return [];
      const text = sourceFailureText(
        sourceName(source.source),
        source.failure,
        locale,
      );
      return [
        ...failureLines(source.failure),
        source.retry
          ? {
              kind: "action",
              text: `${t("common.retry")} · ${text}`,
              action: { kind: "retrySync", plan: source.retry },
            }
          : { kind: "label", text },
        ...explanationLines(source.failure),
      ];
    }),
  ];
  if (now || failures.length) {
    entries.push({ kind: "separator" });
    if (now) entries.push({ kind: "label", text: now });
    entries.push(...failures);
  }
  if (canRefresh && !snapshot.resetting) {
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        text: t("common.refreshNow"),
        action: { kind: "refresh" },
      },
    );
  }
  return entries;
}
