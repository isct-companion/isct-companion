import { useEffect, useEffectEvent, useState, type ReactNode } from "react";
import {
  CircleAlert,
  Clock,
  KeyRound,
  UserRound,
  X,
  type LucideIcon,
} from "lucide-react";
import { DownloadNotice } from "../../components/DownloadNotice";
import { chooseAction } from "../../components/confirm";
import { Button, Group, Text } from "@mantine/core";
import { CoverPanel, IconButton, Notice } from "../../components/ui";
import i18n, { t, type MessageKey } from "../../i18n";
import { timedText } from "../sync/sync-text";
import { desktopBridge } from "../../api/native";
import type {
  SchoolAuthProfile,
  SchoolDownloadEvent,
  SchoolLoadFailure,
  SchoolOtpEnrollment,
  SchoolOtpIntent,
  SchoolSite,
  SchoolWebPage,
  SchoolWebProblem,
} from "../../generated/persistence";
import { type SchoolWebNotice } from "../../api/desktop-bridge";
import styles from "./school-web.module.scss";

/** Core's one-time notes about the page on screen. */
const noticeText: Record<SchoolWebNotice["kind"], MessageKey> = {
  reopened: "web.reopenedThisPageWithoutSending",
};

const problemLook: Record<
  SchoolWebProblem,
  { tone: "warn" | "danger"; icon: LucideIcon }
> = {
  unreachable: { tone: "warn", icon: Clock },
  rejected: { tone: "danger", icon: KeyRound },
  storage: { tone: "danger", icon: CircleAlert },
  "still-sign-in": { tone: "danger", icon: UserRound },
};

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
  // Core drops a cancelled load instead of reporting it.
  cancelled: "web.thisPageCouldNotBeOpened2",
};

/**
 * The lines between a surface's toolbar and the school page: the account being
 * signed in by hand with its Cancel, the popup in front with its close button, a failed load with Retry and Open in browser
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
      {page?.byHand && !page.access && page.account && (
        <Notice
          data-web-notice
          tone="neutral"
          action={
            <Button
              size="compact-xs"
              variant="subtle"
              color="muted"
              onClick={() =>
                void desktopBridge?.closeSchoolWebPopup?.(site).catch(onError)
              }
            >
              {t("common.cancel")}
            </Button>
          }
        >
          {t("web.signIn.byHand", { account: t(accountName[page.account]) })}
        </Notice>
      )}
      {page && page.popups > 0 && (
        <Notice
          data-web-notice
          tone="neutral"
          action={
            <Button
              size="compact-xs"
              variant="subtle"
              onClick={() =>
                void desktopBridge?.closeSchoolWebPopup?.(site).catch(onError)
              }
            >
              {t("web.closeWindow")}
            </Button>
          }
        >
          {t("web.popupWindow")}
        </Notice>
      )}
      {failure && (
        <Notice
          data-web-notice
          tone="danger"
          action={
            failure.url && (
              <>
                {failure.reason !== "cleartext" && (
                  <Button
                    size="compact-xs"
                    variant="subtle"
                    onClick={() =>
                      void desktopBridge
                        ?.navigateSchoolWeb?.(site, failure.url!)
                        .catch(onError)
                    }
                  >
                    {t("common.retry")}
                  </Button>
                )}
                <Button
                  size="compact-xs"
                  variant="subtle"
                  onClick={() =>
                    void desktopBridge
                      ?.openExternal(failure.url!)
                      .catch(onError)
                  }
                >
                  {t("common.openInBrowser")}
                </Button>
              </>
            )
          }
        >
          {t(failureText[failure.reason])}
        </Notice>
      )}
      {notice && (
        <Notice data-web-notice tone="neutral">
          {t(noticeText[notice])}
        </Notice>
      )}
      {download && <DownloadNotice download={download} onError={onError} />}
    </>
  );
}

/**
 * Core signing the view in, or why that stopped (slotledger hhdakh). It sits in
 * the element the native view covers, so it shows only while Core has the view
 * covered.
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
  return (
    <CoverPanel
      {...problemLook[access.problem]}
      title={t(access.title as MessageKey)}
      time={
        access.time
          ? timedText("schoolSession.retryWhen", access.time, i18n.language)
          : undefined
      }
    >
      {access.action === "update-password" && openAccounts && (
        <Button onClick={openAccounts}>{t("web.signIn.updatePassword")}</Button>
      )}
      {access.action === "retry" && (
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
 * The saved account's card at the end of a surface's toolbar (slotledger
 * hhdakh): the native view leaves no room for it over the page. Closed, it
 * stays a small button until the page changes.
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
  // The page the card was closed on, with its site: one surface shows
  // several sites' pages in turn.
  const [closedOn, setClosedOn] = useState<{
    site: SchoolSite;
    url: string | null;
  }>();
  if (!page?.signIn || page.access || !page.account) return null;
  const name = t(accountName[page.account]);
  if (closedOn?.site === site && closedOn.url === page.url)
    return (
      <IconButton
        variant="light"
        color="accent"
        radius="xl"
        size="var(--workspace-control-height)"
        label={t("web.signIn.oneTap")}
        onClick={() => setClosedOn(undefined)}
      >
        <UserRound size={16} aria-hidden />
      </IconButton>
    );
  return (
    <Group
      variant="tools"
      className={styles.webAccountCard}
      role="group"
      aria-label={name}
    >
      <UserRound size={16} aria-hidden />
      <Text size="sm" fw={600} c="ink" truncate>
        {name}
      </Text>
      <Button
        size="compact-xs"
        variant="white"
        onClick={() =>
          void desktopBridge?.reloadSchoolWeb?.(site).catch(onError)
        }
      >
        {t("web.signIn.oneTap")}
      </Button>
      <IconButton
        variant="tool"
        label={t("common.close")}
        onClick={() => setClosedOn({ site, url: page.url })}
      >
        <X aria-hidden />
      </IconButton>
    </Group>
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
  const active = ["sign-in", "checking", "setting-up", "saving"].includes(
    otp.stage,
  );
  // Nothing is left to do on the school's page, and the next step, adding the
  // code to another app, is in Settings. The old code no longer works, so the
  // person is told in a dialog that stays.
  const complete = otp.stage === "complete";
  const finish = useEffectEvent(() => {
    void send("stop");
    openAccounts?.();
    void chooseAction(
      t(otpMessages.complete),
      [{ id: "done", label: t("common.done") }],
      { title: t("otpEnrollment.completeTitle") },
    );
  });
  useEffect(() => {
    if (complete) finish();
  }, [complete]);
  return (
    // A setup under way changes the school account: it reads as more than a
    // hint, and interrupts nobody.
    <Notice
      data-web-notice
      data-otp-setup
      tone={complete ? "ok" : active ? "warn" : "danger"}
      role={active || complete ? "status" : "alert"}
      action={
        <>
          {otp.stage === "save-failed" && (
            <Button
              size="compact-xs"
              variant="subtle"
              onClick={() => void send("retry-save")}
            >
              {t("otpEnrollment.retrySave")}
            </Button>
          )}
          {otp.stage !== "saving" && (
            <Button
              size="compact-xs"
              variant="subtle"
              color="muted"
              onClick={() => void send("stop")}
            >
              {t(active ? "common.cancel" : "common.done")}
            </Button>
          )}
        </>
      }
    >
      {t(otpMessages[otp.stage], { account: otp.owner ?? "" })}
    </Notice>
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
  onError,
}: {
  site: SchoolSite;
  page: SchoolWebPage | undefined;
  icons: { back: ReactNode; forward: ReactNode; reload: ReactNode };
  onError: (error: unknown) => void;
}) {
  const run = (step?: (site: SchoolSite) => Promise<boolean>) =>
    void step?.(site).catch(onError);
  return (
    <>
      {desktopBridge?.schoolWebBack && (
        <IconButton
          variant="tool"
          label={t("common.previousPage")}
          disabled={!page?.back}
          onClick={() => run(desktopBridge?.schoolWebBack)}
        >
          {icons.back}
        </IconButton>
      )}
      {desktopBridge?.schoolWebForward && (
        <IconButton
          variant="tool"
          label={t("common.nextPage")}
          disabled={!page?.forward}
          onClick={() => run(desktopBridge?.schoolWebForward)}
        >
          {icons.forward}
        </IconButton>
      )}
      {desktopBridge?.reloadSchoolWeb && (
        <IconButton
          variant="tool"
          label={t("common.reload")}
          onClick={() => run(desktopBridge?.reloadSchoolWeb)}
        >
          {icons.reload}
        </IconButton>
      )}
    </>
  );
}
