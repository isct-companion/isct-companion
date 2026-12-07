import { Clock, Route, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { t, type MessageKey } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type { VpnStatus } from "../../platform/desktop-bridge";
import { InfoTip, Switch, UiButton } from "../../components/ui";
import { VpnPublishers } from "./VpnPublishers";
import { saveVpnOnDemand, saveVpnPublishers } from "../../store/vpn-settings";
import { vpnErrorText } from "../../lib/vpn-text";
import { confirmAction } from "../../components/confirm";
import { ToolCard, type ToolTone } from "./ToolCard";
import { errorText } from "../../lib/error-text";
import { jstClock } from "../../lib/civil-date";

/** Helper states an install fixes: none yet, an older one, one the system
 * does not start or one from another copy of the app, or one that does not
 * answer (installing registers the daemon afresh from this app). */
const HELPER_INSTALL_FIXES = new Set([
  "helper_not_installed",
  "helper_outdated",
  "helper_not_starting",
  "helper_elsewhere",
  "helper_unreachable",
]);

/** The button that installs, updates, repairs or allows the helper. */
const helperActionLabel = (error?: string | null): MessageKey => {
  switch (error) {
    case "helper_outdated":
      return "tools.campusWifi.vpnUpdate";
    case "helper_needs_approval":
      return "tools.campusWifi.vpnAllow";
    case "helper_not_starting":
    case "helper_elsewhere":
      return "tools.campusWifi.vpnRepair";
    default:
      return "tools.campusWifi.vpnInstall";
  }
};

/** The APM session's countdown as h:mm, or nothing when it is not known. */
const vpnRemaining = (expiresAt: string | null | undefined, now: number) => {
  const end = expiresAt ? Date.parse(expiresAt) : NaN;
  if (Number.isNaN(end)) return undefined;
  const minutes = Math.max(0, Math.floor((end - now) / 60_000));
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
};

type VpnState = { key: MessageKey; tone?: ToolTone };

/** The one word for the state, as the card's status line says it. */
const vpnState = (vpn: VpnStatus | undefined, busy: boolean): VpnState =>
  vpn?.error
    ? { key: "tools.campusWifi.vpnBadgeError", tone: "danger" }
    : vpn?.state === "connected"
      ? { key: "tools.campusWifi.vpnBadgeConnected", tone: "ok" }
      : busy || vpn?.state === "connecting"
        ? { key: "tools.campusWifi.vpnBadgeConnecting", tone: "accent" }
        : vpn?.onCampus
          ? { key: "tools.campusWifi.vpnBadgeOnCampus" }
          : vpn?.demandPausedUntil
            ? { key: "tools.campusWifi.vpnBadgePaused", tone: "warn" }
            : vpn?.onDemand
              ? { key: "tools.campusWifi.vpnBadgeStandby" }
              : { key: "tools.campusWifi.vpnBadgeOff" };

/**
 * The campus VPN: one press signs in to the APM with the saved Tokyo Tech
 * account and starts the tunnel, installing the helper once if it is needed.
 */
export function CampusVpn({ notify }: { notify: (message: string) => void }) {
  const [vpn, setVpn] = useState<VpnStatus>();
  const [vpnBusy, setVpnBusy] = useState(false);
  const vpnConnected = vpn?.state === "connected";
  const [now, setNow] = useState(() => Date.now());

  // The countdown moves by the minute while the tunnel is up.
  useEffect(() => {
    if (!vpnConnected || !vpn?.expiresAt) return;
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, [vpnConnected, vpn?.expiresAt]);

  useEffect(() => {
    let current = true;
    void desktopBridge
      ?.vpnStatus?.()
      .catch(() => undefined)
      .then((next) => current && setVpn(next));
    // The minute check reports a tunnel that ended while the page is open.
    const stop = desktopBridge?.onVpnStatus?.((next) => {
      setNow(Date.now());
      setVpn(next);
    });
    return () => {
      current = false;
      stop?.();
    };
  }, []);

  // A helper still waiting for the person to allow it (macOS Login Items)
  // is shown as such and goes no further: a connect would spend a one-time
  // login on a helper that cannot start the tunnel. So is one an install
  // just failed to bring up, with what to try next, so the same button is
  // not pressed in a loop.
  const allowed = (next: VpnStatus) => {
    if (next.error && HELPER_INSTALL_FIXES.has(next.error)) {
      setVpn(next);
      notify(
        t(
          next.error === "helper_not_starting" ||
            next.error === "helper_elsewhere"
            ? "tools.campusWifi.vpnRepairDidNotTake"
            : "tools.campusWifi.vpnInstallDidNotTake",
        ),
      );
      return undefined;
    }
    // A registration the system will not let go of needs the person's reset
    // and restart, which the card says; neither a connect nor another
    // install can get past it.
    if (
      next.error !== "helper_needs_approval" &&
      next.error !== "helper_registration_stuck"
    )
      return next;
    setVpn(next);
    return undefined;
  };

  // The helper, installed or updated once with the person's consent; the
  // status after it, or nothing when they declined or it waits for approval.
  const readyHelper = async () => {
    if (!desktopBridge?.vpnStatus) return;
    const next = await desktopBridge.vpnStatus();
    // Allowed by now, or System Settings opens at it once more.
    if (next.error === "helper_needs_approval")
      return allowed(await desktopBridge.vpnInstall!());
    if (!next.error || !HELPER_INSTALL_FIXES.has(next.error)) return next;
    const confirmed = await confirmAction(
      next.error === "helper_not_installed"
        ? t("tools.campusWifi.vpnInstallNeeded")
        : vpnErrorText(next),
      t(helperActionLabel(next.error)),
      { title: t("tools.campusWifi.campusVpn"), danger: false },
    );
    return confirmed ? allowed(await desktopBridge.vpnInstall!()) : undefined;
  };

  // One press: install the helper once if needed, then Core signs in to the
  // campus VPN with the saved Tokyo Tech account and connects.
  const connectVpn = async () => {
    if (!desktopBridge?.vpnConnect) return;
    setVpnBusy(true);
    try {
      const next = await readyHelper();
      if (!next) return;
      setVpn(next);
      // Any error here is the last attempt's, which the helper keeps reporting
      // until the next start. `vpn_connect` itself stops on a helper it cannot
      // use, before it spends a login.
      if (next.state === "connected") return;
      // On campus the school's network reaches campus hosts already; a
      // tunnel would only take one of its few VPN ports.
      if (
        next.onCampus &&
        !(await confirmAction(
          t("tools.campusWifi.vpnOnCampusBody"),
          t("tools.campusWifi.vpnConnectAnyway"),
          { title: t("tools.campusWifi.vpnOnCampusTitle"), danger: false },
        ))
      )
        return;
      setVpn({ state: "connecting" });
      const outcome = await desktopBridge.vpnConnect();
      setNow(Date.now());
      setVpn(outcome);
      if (outcome.error) notify(vpnErrorText(outcome));
    } catch (error) {
      notify(errorText(error) ?? t("common.signInFailed"));
    } finally {
      setVpnBusy(false);
    }
  };

  // Installs or updates the helper only: automatic management connects by
  // itself once it is there.
  const installHelper = async () => {
    setVpnBusy(true);
    try {
      const next = await readyHelper();
      if (next) setVpn(next);
    } catch (error) {
      notify(errorText(error) ?? t("common.signInFailed"));
    } finally {
      setVpnBusy(false);
    }
  };

  const disconnectVpn = async () => {
    if (!desktopBridge?.vpnDisconnect) return;
    setVpnBusy(true);
    try {
      setVpn(await desktopBridge.vpnDisconnect());
    } catch (error) {
      notify(errorText(error) ?? t("common.signInFailed"));
    } finally {
      setVpnBusy(false);
    }
  };

  // Standby needs the current helper, as a connect does.
  const setOnDemand = async (enabled: boolean) => {
    if (!desktopBridge?.vpnOnDemand) return;
    setVpnBusy(true);
    try {
      if (enabled && !(await readyHelper())) return;
      setVpn(await desktopBridge.vpnOnDemand(enabled));
      await saveVpnOnDemand(enabled);
    } catch (error) {
      notify(errorText(error) ?? t("common.signInFailed"));
    } finally {
      setVpnBusy(false);
    }
  };

  // Persist first, then let Core take it and route it; Core normalizes, so
  // an entry it could not read is what the returned list leaves out.
  const setPublishers = async (list: string[] | undefined) => {
    if (!desktopBridge?.vpnPublishers) return;
    const next = await desktopBridge.vpnPublishers(list ?? null);
    setVpn(next);
    await saveVpnPublishers(
      next.publishersDefault ? undefined : next.publishers,
    );
    return next;
  };

  const unavailable = vpn?.state === "unavailable";
  const state = vpnState(vpn, vpnBusy);
  const remaining = vpnConnected ? vpnRemaining(vpn.expiresAt, now) : undefined;
  const helperNeeded =
    vpn?.error === "helper_needs_approval" ||
    (!!vpn?.error && HELPER_INSTALL_FIXES.has(vpn.error));
  // A line only when something needs saying beyond the state.
  const detail = vpn?.error
    ? vpnErrorText(vpn)
    : vpn?.demandPausedUntil && !vpnConnected
      ? t("tools.campusWifi.vpnPausedUntil", {
          time: jstClock(new Date(vpn.demandPausedUntil)),
        })
      : undefined;
  // Automatic management connects and disconnects by itself: a press beside
  // it would only be undone by the next use, so it shows none. The helper
  // still needs the person's consent to install, in either mode.
  const action =
    vpn?.error === "helper_registration_stuck" ? null : helperNeeded ? (
      <UiButton
        className="button small"
        disabled={vpnBusy}
        onClick={() => void installHelper()}
      >
        {t(helperActionLabel(vpn?.error))}
      </UiButton>
    ) : vpn?.onDemand ? null : (
      // Connect is the card's primary press; Disconnect is a plain secondary
      // one, so the connected state is read from the status line, not from
      // a green button.
      <UiButton
        className={`button small${vpnConnected ? "" : " primary"}`}
        disabled={vpnBusy}
        onClick={() => void (vpnConnected ? disconnectVpn() : connectVpn())}
      >
        {t(
          vpnConnected
            ? "tools.campusWifi.vpnDisconnect"
            : "tools.campusWifi.vpnConnect",
        )}
      </UiButton>
    );

  if (unavailable)
    return (
      <ToolCard
        icon={<ShieldCheck aria-hidden strokeWidth={1.75} />}
        title="tools.campusWifi.campusVpn"
        status={t("tools.campusWifi.vpnUnavailable")}
        actions={null}
      />
    );
  return (
    <ToolCard
      icon={<ShieldCheck aria-hidden strokeWidth={1.75} />}
      title="tools.campusWifi.campusVpn"
      info={
        <InfoTip label={t("tools.campusWifi.vpnRulesLabel")}>
          {t("tools.campusWifi.vpnRules")}
        </InfoTip>
      }
      status={vpn && t(state.key)}
      tone={state.tone}
      actions={
        <>
          {vpn && (
            // The person's choice sits apart from the press, on the left.
            <div className="toolCardOption">
              <Switch
                label={t("tools.campusWifi.vpnOnDemand")}
                checked={Boolean(vpn.onDemand)}
                disabled={vpnBusy}
                onCheckedChange={(enabled) => void setOnDemand(enabled)}
              />
            </div>
          )}
          {action}
        </>
      }
    >
      {vpn && (
        <dl className="toolCardFacts">
          <div>
            <dt>
              <Route aria-hidden size={14} strokeWidth={1.75} />
            </dt>
            <dd>
              {t("tools.campusWifi.vpnRoutes", {
                count: vpn.publishers?.length ?? 0,
              })}
              <VpnPublishers
                publishers={vpn.publishers ?? []}
                isDefault={vpn.publishersDefault ?? true}
                onChange={setPublishers}
              />
            </dd>
          </div>
          {remaining && (
            <div>
              <dt>
                <Clock aria-hidden size={14} strokeWidth={1.75} />
              </dt>
              <dd>
                {t("tools.campusWifi.vpnSessionLeft", { time: remaining })}
              </dd>
            </div>
          )}
          {detail && <p className="toolCardDetail">{detail}</p>}
        </dl>
      )}
    </ToolCard>
  );
}
