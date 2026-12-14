import { useEffect, useState, type ReactNode } from "react";
import {
  CircleAlert,
  Clock,
  KeyRound,
  UserRound,
  X,
  type LucideIcon,
} from "lucide-react";
import { DownloadNotice, WebNotice } from "../../components/DownloadNotice";
import { Button, CoverPanel, Tooltip, UiButton } from "../../components/ui";
import i18n, { t, type MessageKey } from "../../i18n";
import { timedText } from "../../lib/sync-text";
import { desktopBridge } from "../../platform/native";
import type {
  SchoolAuthProfile,
  SchoolSite,
} from "../../generated/persistence";
import {
  type SchoolDownloadEvent,
  type SchoolLoadFailure,
  type SchoolOtpEnrollment,
  type SchoolOtpIntent,
  type SchoolWebNotice,
  type SchoolWebPage,
  type SchoolWebProblem,
} from "../../platform/desktop-bridge";

/** Core's one-time notes about the page on screen. */
const noticeText: Record<SchoolWebNotice["kind"], MessageKey> = {
  reopened: "web.reopenedThisPageWithoutSending",
};

/** The panel over a view whose sign-in stopped: who acts, and its title. */
const problemPanel: Record<
  SchoolWebProblem,
  { tone: "warn" | "danger"; icon: LucideIcon; title: MessageKey }
> = {
  unreachable: { tone: "warn", icon: Clock, title: "web.signIn.unreachable" },
  rejected: { tone: "danger", icon: KeyRound, title: "web.signIn.rejected" },
  storage: { tone: "danger", icon: CircleAlert, title: "web.signIn.storage" },
  "still-sign-in": {
    tone: "danger",
    icon: UserRound,
    title: "web.signIn.stillSignIn",
  },
};

/** Core's hold on an account's sign-ins (its `notice`): the panel's title,
 * and when it carries on. */
const holdPanel: Record<string, { title: MessageKey; at: MessageKey }> = {
  "web.signIn.rateLimited": {
    title: "web.signIn.rateLimited",
    at: "web.signIn.rateLimitedAt",
  },
  "web.signIn.failurePause": {
    title: "web.signIn.failurePause",
    at: "web.signIn.failurePauseAt",
  },
};

/** The account a site signs in with, as the account card names it. */
const accountName: Record<SchoolAuthProfile, MessageKey> = {
  science: "settings.registry.scienceTokyoAccount",
  "tokyo-tech": "settings.registry.tokyoTechAccount",
};

/** What the notice under the address says when a page did not load. */
const failureText: Record<SchoolLoadFailure, MessageKey> = {
  offline: "web.thisPageCouldNotBe",
  "host-not-found": "web.thisPageCouldNotBeOpened",
  unreachable: "web.thisPageCouldNotBeOpenedIts",
  insecure: "web.thisPageCouldNotBeOpenedThe",
  cleartext: "web.thisPageUsesAnUnencrypted",
  other: "web.thisPageCouldNotBeOpened2",
};

/**
 * The lines between a surface's toolbar and the school page: the popup in
 * front with its close button, a failed load with Retry and Open in browser
 * (all from Core's page, so every surface shows the same), Core's one-time
 * note that a reload was sent without the form, and a file being saved to
 * Downloads, then saved with its Reveal button. They sit outside the element
 * the native view covers, which a toast at the bottom of the window does not.
 * A sign-in Core runs or stopped is the view's panel (`SchoolWebPanel`), and
 * the saved account's sign-in is the toolbar's card (`SchoolWebAccountCard`).
 */
export function SchoolWebNotices({
  site,
  page,
  onError,
  openAccounts,
}: {
  site: SchoolSite;
  page: SchoolWebPage | undefined;
  onError: (error: unknown) => void;
  openAccounts?: () => void;
}) {
  const [notice, setNotice] = useState<SchoolWebNotice["kind"]>();
  useEffect(() => {
    let clear: number | undefined;
    const dispose = desktopBridge?.onSchoolWebNotice?.((next) => {
      if (next.site !== site) return;
      window.clearTimeout(clear);
      setNotice(next.kind);
      clear = window.setTimeout(() => setNotice(undefined), 6000);
    });
    return () => {
      dispose?.();
      window.clearTimeout(clear);
      setNotice(undefined);
    };
  }, [site]);
  const [download, setDownload] = useState<SchoolDownloadEvent>();
  useEffect(() => {
    let clear: number | undefined;
    const dispose = desktopBridge?.onSchoolDownload?.((event) => {
      if (event.site !== site) return;
      window.clearTimeout(clear);
      setDownload(event);
      if (event.state !== "started")
        clear = window.setTimeout(() => setDownload(undefined), 30_000);
    });
    return () => {
      dispose?.();
      window.clearTimeout(clear);
      setDownload(undefined);
    };
  }, [site]);
  const failure = page?.notice;
  return (
    <>
      {page?.otp && (
        <OtpNotice
          key={page.otp.id}
          otp={page.otp}
          onError={onError}
          openAccounts={openAccounts}
        />
      )}
      {page && page.popups > 0 && (
        <WebNotice>
          <span>{t("web.popupWindow")}</span>
          <UiButton
            type="button"
            onClick={() =>
              void desktopBridge?.closeSchoolWebPopup?.(site).catch(onError)
            }
          >
            {t("web.closeWindow")}
          </UiButton>
        </WebNotice>
      )}
      {failure && (
        <WebNotice warning>
          <span>{t(failureText[failure.reason])}</span>
          {failure.url && failure.reason !== "cleartext" && (
            <UiButton
              type="button"
              onClick={() =>
                void desktopBridge
                  ?.navigateSchoolWeb?.(site, failure.url!)
                  .catch(onError)
              }
            >
              {t("common.retry")}
            </UiButton>
          )}
          {failure.url && (
            <UiButton
              type="button"
              onClick={() =>
                void desktopBridge?.openExternal(failure.url!).catch(onError)
              }
            >
              {t("common.openInBrowser")}
            </UiButton>
          )}
        </WebNotice>
      )}
      {notice && (
        <WebNotice>
          <span>{t(noticeText[notice])}</span>
        </WebNotice>
      )}
      {download && <DownloadNotice download={download} onError={onError} />}
    </>
  );
}

/**
 * What takes the place of a view Core keeps out of sight (slotledger
 * hhdakh): Core signing it in, or why its sign-in stopped, with "Sign in
 * manually", which hands the page to the person (`cancelSchoolWebSignIn`).
 * It sits in the element the native view covers, so it shows only while Core
 * has the view covered.
 */
export function SchoolWebPanel({
  site,
  page,
  onError,
  openAccounts,
}: {
  site: SchoolSite;
  page: SchoolWebPage | undefined;
  onError: (error: unknown) => void;
  openAccounts?: () => void;
}) {
  const access = page?.access;
  if (!access) return null;
  const manual = (
    <Button
      variant="subtle"
      onClick={() =>
        void desktopBridge?.cancelSchoolWebSignIn?.(site).catch(onError)
      }
    >
      {t("web.signIn.manual")}
    </Button>
  );
  if (access.kind === "signing-in")
    return (
      <CoverPanel
        tone="accent"
        icon={UserRound}
        busy
        title={t("web.signIn.signingIn")}
      >
        {manual}
      </CoverPanel>
    );
  const hold = access.notice ? holdPanel[access.notice] : undefined;
  const panel = problemPanel[access.problem];
  return (
    <CoverPanel
      tone={hold ? "warn" : panel.tone}
      icon={hold ? Clock : panel.icon}
      title={t(hold?.title ?? panel.title)}
      time={hold && timedText(hold.at, access.time, i18n.language)}
    >
      {access.problem === "rejected" && openAccounts && (
        <Button onClick={openAccounts}>{t("web.signIn.updatePassword")}</Button>
      )}
      {access.problem === "unreachable" && !hold && (
        <Button
          variant="light"
          onClick={() =>
            void desktopBridge?.reloadSchoolWeb?.(site).catch(onError)
          }
        >
          {t("common.retry")}
        </Button>
      )}
      {manual}
    </CoverPanel>
  );
}

/**
 * The saved account's card at the end of a surface's toolbar, as a password
 * manager offers a login (slotledger hhdakh): on a sign-in page Core could
 * sign in and is not signing in now, one tap signs it in (Reload). Closed,
 * it stays a small button until the page changes. The native view leaves no
 * room for it over the page.
 */
export function SchoolWebAccountCard({
  site,
  page,
  onError,
}: {
  site: SchoolSite;
  page: SchoolWebPage | undefined;
  onError: (error: unknown) => void;
}) {
  const [closedOn, setClosedOn] = useState<string | null>();
  if (!page?.signIn || page.access || !page.account) return null;
  const name = t(accountName[page.account]);
  if (closedOn === page.url)
    return (
      <Tooltip label={name}>
        <UiButton
          type="button"
          className="iconButton webPill webAccountDot"
          aria-label={t("web.signIn.oneTap")}
          onClick={() => setClosedOn(undefined)}
        >
          <UserRound aria-hidden size={15} />
        </UiButton>
      </Tooltip>
    );
  return (
    <div className="webPill webAccountCard" role="group" aria-label={name}>
      <UserRound aria-hidden size={15} />
      <span>{name}</span>
      <Button
        variant="light"
        onClick={() =>
          void desktopBridge?.reloadSchoolWeb?.(site).catch(onError)
        }
      >
        {t("web.signIn.oneTap")}
      </Button>
      <Tooltip label={t("common.close")}>
        <UiButton
          type="button"
          className="iconButton"
          aria-label={t("common.close")}
          onClick={() => setClosedOn(page.url)}
        >
          <X aria-hidden size={14} />
        </UiButton>
      </Tooltip>
    </div>
  );
}

const otpMessages: Record<SchoolOtpEnrollment["stage"], MessageKey> = {
  "sign-in": "otpEnrollment.signIn",
  checking: "otpEnrollment.checking",
  "setting-up": "otpEnrollment.settingUp",
  saving: "otpEnrollment.saving",
  complete: "otpEnrollment.complete",
  "account-mismatch": "otpEnrollment.accountMismatch",
  incomplete: "otpEnrollment.incomplete",
  unknown: "otpEnrollment.unknown",
  "save-failed": "otpEnrollment.saveFailed",
};

function OtpNotice({
  otp,
  onError,
  openAccounts,
}: {
  otp: SchoolOtpEnrollment;
  onError: (error: unknown) => void;
  openAccounts?: () => void;
}) {
  const send = (intent: SchoolOtpIntent) =>
    desktopBridge?.schoolOtpIntent?.(otp.id, intent).catch(onError);
  const active = ["sign-in", "checking", "setting-up"].includes(otp.stage);
  return (
    <WebNotice className="otpEnrollmentNotice">
      <span>{t(otpMessages[otp.stage], { account: otp.owner ?? "" })}</span>
      {openAccounts && otp.stage === "complete" && (
        <OpenAccounts
          label="otpEnrollment.settings"
          openAccounts={openAccounts}
        />
      )}
      {otp.stage === "save-failed" && (
        <UiButton type="button" onClick={() => void send("retry-save")}>
          {t("otpEnrollment.retrySave")}
        </UiButton>
      )}
      {otp.stage !== "saving" && (
        <UiButton type="button" onClick={() => void send("stop")}>
          {t(active ? "common.cancel" : "common.done")}
        </UiButton>
      )}
    </WebNotice>
  );
}

/** Settings › Accounts. Only a surface inside the app's routes has somewhere
 * to go. */
function OpenAccounts({
  label,
  openAccounts,
}: {
  label: MessageKey;
  openAccounts: () => void;
}) {
  return (
    <UiButton type="button" onClick={openAccounts}>
      {t(label)}
    </UiButton>
  );
}

/**
 * Back, Forward and Reload for the page in front. Core decides what each
 * does (Back closes a popup at the start of its history); a button is
 * disabled only when Core says it would do nothing.
 */
export function SchoolWebNavigation({
  site,
  page,
  icons,
  className,
  onError,
}: {
  site: SchoolSite;
  page: SchoolWebPage | undefined;
  icons: { back: ReactNode; forward: ReactNode; reload: ReactNode };
  /** The surface's own button look. */
  className: { back: string; forward: string; reload: string };
  onError: (error: unknown) => void;
}) {
  const run = (step?: (site: SchoolSite) => Promise<boolean>) =>
    void step?.(site).catch(onError);
  return (
    <>
      {desktopBridge?.schoolWebBack && (
        <Tooltip label={t("common.previousPage")}>
          <UiButton
            type="button"
            className={className.back}
            aria-label={t("common.previousPage")}
            disabled={!page?.back}
            onClick={() => run(desktopBridge?.schoolWebBack)}
          >
            {icons.back}
          </UiButton>
        </Tooltip>
      )}
      {desktopBridge?.schoolWebForward && (
        <Tooltip label={t("common.nextPage")}>
          <UiButton
            type="button"
            className={className.forward}
            aria-label={t("common.nextPage")}
            disabled={!page?.forward}
            onClick={() => run(desktopBridge?.schoolWebForward)}
          >
            {icons.forward}
          </UiButton>
        </Tooltip>
      )}
      {desktopBridge?.reloadSchoolWeb && (
        <Tooltip label={t("common.reload")}>
          <UiButton
            type="button"
            className={className.reload}
            aria-label={t("common.reload")}
            onClick={() => run(desktopBridge?.reloadSchoolWeb)}
          >
            {icons.reload}
          </UiButton>
        </Tooltip>
      )}
    </>
  );
}
