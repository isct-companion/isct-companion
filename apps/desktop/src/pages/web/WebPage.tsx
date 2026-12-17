import {
  SCHOOL_START_URLS,
  type SchoolSite,
} from "../../generated/persistence";
import { openExternalUrl } from "../../platform/external-url";
import {
  AppWindow,
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Lock,
  Minus,
  Plus,
  RotateCw,
  WandSparkles,
} from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { ErrorBanner, Tooltip, UiButton, UiInput } from "../../components/ui";
import { ExternalCue } from "../../components/ExternalLink";
import { t } from "../../i18n";
import type { SchoolWebEntry } from "../../platform/desktop-bridge";
import { serviceTiers } from "./services";
import {
  boundsOf,
  followBounds,
  SchoolWebAccountCard,
  SchoolWebNavigation,
  SchoolWebNotices,
  SchoolWebPanel,
  useSchoolWebPage,
} from "../../features/school-web";
import type { Workspace } from "../../lib/model";
import { desktopBridge } from "../../platform/native";
import { siteName } from "../../lib/school-sites";
import { schoolWebExit } from "../../platform/school-web-exit";
import { type Platform } from "../../platform/capabilities";
import { errorText } from "../../lib/error-text";
import { withRecords } from "../../platform/records";
import { useAppModalOpen } from "../../components/ui/modal-state";
import { TitleRow } from "../../components/TitleRow";

const clamp = (value: number, minimum: number, maximum: number) =>
  Math.min(maximum, Math.max(minimum, value));

/** This page's id as a presenter of the school views (`SchoolWebEntry`). */
const surface = "web";
/** View state the page keeps on this device, outside Core like the phones'
 * own (slotledger k3s0kr): the site shown last and the zoom. */
const ACTIVE_SITE = "isct-companion-active-school-site";
/** What Settings asked this page to open (`showLoginPage` in App.tsx), in the
 * session's storage: the site and how. It holds for one opening; kept, it
 * would take the person back to that site from every tab they choose. */
const REQUESTED_SITE = "isct-companion-active-school-site";
const REQUESTED_ENTRY = "isct-companion-school-entry";
const dropRequest = () => {
  sessionStorage.removeItem(REQUESTED_SITE);
  sessionStorage.removeItem(REQUESTED_ENTRY);
};
const ZOOM = "isct-companion-school-web-zoom";

const normalizeAddress = (raw: string) => {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error(t("web.enterASchoolURL"));
  const url = new URL(
    /^[a-z][a-z\d+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`,
  );
  if (url.protocol !== "https:" && url.protocol !== "http:")
    throw new Error(t("web.enterAnHTTPOrHTTPS"));
  return url.toString();
};

function WebBody({
  platform,
  data,
  notify,
  schoolWebAvailable,
  requestedUrl,
  request,
  returnLabel,
  onReturn,
  openAccounts,
  active = true,
}: {
  /** False while another page is shown; the page stays mounted (keep alive). */
  active?: boolean;
  platform: Platform;
  data: Workspace;
  notify: (s: string) => void;
  schoolWebAvailable: boolean;
  requestedUrl?: string;
  request?: number;
  returnLabel?: string;
  onReturn?: () => void;
  openAccounts?: () => void;
}) {
  const [site, setSite] = useState<SchoolSite>(() => {
    if (requestedUrl) return "science-lms";
    const saved = localStorage.getItem(ACTIVE_SITE);
    return saved && saved in siteName
      ? (saved as SchoolSite)
      : "science-portal";
  });
  const initialUrl = requestedUrl ?? SCHOOL_START_URLS[site];
  /** Progress while the page opens; a failure shows above the page. */
  const [status, setStatus] = useState("");
  const [failure, setFailure] = useState<{ text: string; retry: boolean }>();
  /** Bumped by Retry: opens the site again. */
  const [attempt, setAttempt] = useState(0);
  /** The address outside the embedded view (preview, separate window). */
  const [currentUrl, setCurrentUrl] = useState(initialUrl);
  const [address, setAddress] = useState(initialUrl);
  const [zoom, setStoredZoom] = useState(
    () => Number(localStorage.getItem(ZOOM)) || 1,
  );
  const setZoom = (value: number) => {
    localStorage.setItem(ZOOM, String(value));
    setStoredZoom(value);
  };
  const resolvedZoom = clamp(zoom, 0.5, 2);
  const host = useRef<HTMLDivElement>(null);
  const addressInput = useRef<HTMLInputElement>(null);
  const editingAddress = useRef(false);
  const openedRequest = useRef<string | undefined>(undefined);
  const requestKey = requestedUrl
    ? JSON.stringify([requestedUrl, request])
    : undefined;
  const embedded =
    Boolean(desktopBridge?.setSchoolWebBounds) && schoolWebAvailable;
  const modalOpen = useAppModalOpen();
  const page = useSchoolWebPage(embedded ? site : undefined);
  const shownUrl = page?.url;
  const failed = (error: unknown) =>
    setFailure({ text: errorText(error) ?? t("web.unavailable"), retry: true });

  useEffect(() => {
    if (!desktopBridge || !schoolWebAvailable) return;
    void desktopBridge.configureSchoolWebPolicy({
      restoreAcrossRestarts: true,
      idleMinutes: 10,
    });
  }, [schoolWebAvailable]);

  useEffect(() => {
    if (shownUrl && !editingAddress.current) setAddress(shownUrl);
  }, [shownUrl]);

  useEffect(() => {
    if (!editingAddress.current && addressInput.current)
      addressInput.current.scrollLeft = 0;
  }, [address]);

  useEffect(() => {
    if (!embedded || !desktopBridge || !active || modalOpen) return;
    const target =
      requestedUrl && openedRequest.current !== requestKey
        ? requestedUrl
        : undefined;
    // Settings asks for a site while this page is kept alive.
    const requested = sessionStorage.getItem(REQUESTED_SITE);
    if (!target && requested && requested in siteName && requested !== site) {
      setSite(requested as SchoolSite);
      return;
    }
    const pending =
      !target && requested === site
        ? sessionStorage.getItem(REQUESTED_ENTRY)
        : null;
    let cancelled = false;
    let ready = false;
    setStatus(t("web.opening"));
    setFailure(undefined);
    void schoolWebExit
      .settled()
      .then(() => {
        if (cancelled) return undefined;
        return (
          target
            ? desktopBridge!.resolveSchoolUrl(target, site)
            : Promise.resolve({ site, url: undefined })
        ).then((resolved) => {
          if (cancelled) return undefined;
          if (resolved.site !== site) {
            setSite(resolved.site);
            return undefined;
          }
          if (!target && requested === site) dropRequest();
          const entry: SchoolWebEntry = resolved.url
            ? { kind: "go", url: resolved.url }
            : pending !== null
              ? (JSON.parse(pending) as SchoolWebEntry)
              : { kind: "resume" };
          return desktopBridge!.openSchoolSite(
            resolved.site,
            boundsOf(host.current),
            surface,
            entry,
          );
        });
      })
      .then(async (state) => {
        if (cancelled || !state) return;
        ready = true;
        openedRequest.current = requestKey;
        if (!editingAddress.current) setAddress(state.url);
        setStatus("");
        await desktopBridge?.setSchoolWebZoom?.(site, resolvedZoom);
      })
      .catch((error) => {
        if (cancelled) return;
        setStatus("");
        failed(error);
      });
    const stop = followBounds(
      () => host.current,
      () => ready,
    );
    return () => {
      cancelled = true;
      stop();
      void desktopBridge?.leaveSchoolWeb?.(surface).catch(failed);
    };
    // Site changes intentionally reuse the resident view and its shared session.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [site, embedded, active, requestKey, modalOpen, attempt]);

  /** Re-selecting the site's tab opens its start page, as on the phones: a
   * sign-out leaves the LMS view on the portal, which Reload would reopen.
   * Core closes the popups over the view first. */
  const goHome = () => {
    if (!desktopBridge || schoolWebExit.pending) return;
    const start = SCHOOL_START_URLS[site];
    setAddress(start);
    setFailure(undefined);
    void desktopBridge
      .openSchoolSite(site, boundsOf(host.current), surface, {
        kind: "go",
        url: start,
      })
      .catch(failed);
  };

  const choose = (next: SchoolSite) => {
    if (schoolWebExit.pending) return;
    if (next === site && embedded) {
      goHome();
      return;
    }
    dropRequest();
    localStorage.setItem(ACTIVE_SITE, next);
    const nextUrl = SCHOOL_START_URLS[next];
    setCurrentUrl(nextUrl);
    setAddress(nextUrl);
    setSite(next);
  };

  const navigate = async (event: FormEvent) => {
    event.preventDefault();
    try {
      const target = normalizeAddress(address);
      if (!desktopBridge)
        throw new Error(t("web.schoolNavigationNeedsTheInstalled"));
      const resolved = await desktopBridge.resolveSchoolUrl(target, site);
      await openTarget(resolved.url, resolved.site);
    } catch (error) {
      setStatus("");
      setFailure({
        text: errorText(error) ?? t("web.invalidAddress"),
        retry: false,
      });
    }
  };

  /** Shows `target` in its service's view and switches the picker to it. */
  const openTarget = async (target: string, destination: SchoolSite) => {
    setAddress(target);
    setStatus(t("web.opening"));
    setFailure(undefined);
    if (embedded && desktopBridge?.navigateSchoolWeb) {
      const navigated = await desktopBridge.navigateSchoolWeb(
        destination,
        target,
      );
      if (!navigated) {
        await desktopBridge.openSchoolSite(
          destination,
          boundsOf(host.current),
          surface,
          { kind: "go", url: target },
        );
      }
    }
    if (destination !== site) {
      localStorage.setItem(ACTIVE_SITE, destination);
      setSite(destination);
    }
    setCurrentUrl(target);
    setStatus("");
  };
  const setPageZoom = (next: number) => {
    const value = Math.round(clamp(next, 0.5, 2) * 10) / 10;
    setZoom(value);
    if (embedded)
      void desktopBridge
        ?.setSchoolWebZoom?.(site, value)
        .catch(() => setStatus(t("web.zoomCouldNotBeChanged")));
  };

  // The site's styles, the app's look and the person's own:
  // Core sends a switch only when there are some, and reloads the page when
  // it turns.
  const styles = embedded ? (page?.styles ?? null) : null;
  const stylesLabel = t(
    styles ? "web.turnOffSiteStyles" : "web.turnOnSiteStyles",
  );
  const toggleStyles = () => {
    if (styles === null) return;
    void desktopBridge
      ?.setSchoolPageStyles?.(site, !styles)
      .catch(() => setStatus(t("web.siteStylesCouldNotBeChanged")));
  };

  const targetUrl = shownUrl || currentUrl || SCHOOL_START_URLS[site];
  // Without the embedded view a school page opens in a school window of the
  // app; otherwise "outside" is the system browser. The label says which.
  const opensSchoolWindow = Boolean(
    desktopBridge && schoolWebAvailable && !embedded,
  );
  const outsideLabel = t(
    opensSchoolWindow ? "web.openInSchoolWindow" : "common.openInBrowser",
  );
  const openOutside = () => {
    if (opensSchoolWindow && desktopBridge) {
      void desktopBridge
        .openSchoolSite(site, undefined, surface, {
          kind: "go",
          url: targetUrl,
        })
        .catch(() => notify(t("web.theSchoolWindowCouldNot")));
    } else {
      void openExternalUrl(targetUrl, platform).catch(() =>
        notify(t("web.couldNotOpenTheSystem")),
      );
    }
  };

  const frameable = site !== "science-lms";
  return (
    <div className="page web servicesPage">
      <section className="webWorkspace" aria-label={t(siteName[site])}>
        {/* The school sites are tabs in the window's top row, as a browser's
            are; the page below takes the whole width. */}
        <TitleRow nav className="webTitleRow">
          <nav className="webTabs" aria-label={t("web.schoolServices")}>
            {serviceTiers.map((tier, tierIndex) => (
              <div className="webTabGroup" key={tier.frequency}>
                {tierIndex > 0 && <span className="webTabDivider" />}
                {tier.sites.map((key) => (
                  <UiButton
                    type="button"
                    className={site === key ? "webTab active" : "webTab"}
                    aria-current={site === key ? "page" : undefined}
                    data-frequency={tier.frequency}
                    title={t(siteName[key])}
                    onClick={() => choose(key)}
                    key={key}
                  >
                    <i aria-hidden="true" />
                    <span>{t(siteName[key])}</span>
                  </UiButton>
                ))}
              </div>
            ))}
          </nav>
        </TitleRow>
        {/* The page's own tools, under the tabs. */}
        <form className="webToolbar" onSubmit={(event) => void navigate(event)}>
          <div className="webPill webNav">
            {onReturn && (
              <Tooltip label={t("web.backToPage", { page: returnLabel })}>
                <UiButton
                  type="button"
                  className="iconButton"
                  aria-label={t("web.backToPage", { page: returnLabel })}
                  onClick={onReturn}
                >
                  <ArrowLeft />
                </UiButton>
              </Tooltip>
            )}
            {embedded && (
              <SchoolWebNavigation
                site={site}
                page={page}
                icons={{
                  back: <ChevronLeft />,
                  forward: <ChevronRight />,
                  reload: <RotateCw />,
                }}
                className={{
                  back: "iconButton",
                  forward: "iconButton",
                  reload: "iconButton",
                }}
                onError={failed}
              />
            )}
          </div>
          <div className="webPill webAddress">
            {/* The lock means an encrypted page, so plain http shows none. */}
            {targetUrl.startsWith("https:") && (
              <Lock className="webSecure" aria-hidden="true" />
            )}
            <UiInput
              ref={addressInput}
              className="webAddressInput"
              aria-label={t("web.currentURL")}
              spellCheck={false}
              value={address}
              onChange={(event) => setAddress(event.currentTarget.value)}
              onFocus={(event) => {
                editingAddress.current = true;
                event.currentTarget.select();
              }}
              onBlur={() => {
                editingAddress.current = false;
                if (addressInput.current) addressInput.current.scrollLeft = 0;
              }}
            />
            <span className="webStatus" role="status">
              {status}
            </span>
          </div>
          <div className="webPill webZoom" aria-label={t("web.pageZoom")}>
            <Tooltip label={t("common.zoomOut")}>
              <UiButton
                type="button"
                className="iconButton"
                aria-label={t("common.zoomOut")}
                disabled={resolvedZoom <= 0.5}
                onClick={() => setPageZoom(resolvedZoom - 0.1)}
              >
                <Minus />
              </UiButton>
            </Tooltip>
            <Tooltip label={t("web.resetZoom")}>
              <UiButton
                type="button"
                className="zoomValue"
                onClick={() => setPageZoom(1)}
              >
                {Math.round(resolvedZoom * 100)}%
              </UiButton>
            </Tooltip>
            <Tooltip label={t("common.zoomIn")}>
              <UiButton
                type="button"
                className="iconButton"
                aria-label={t("common.zoomIn")}
                disabled={resolvedZoom >= 2}
                onClick={() => setPageZoom(resolvedZoom + 0.1)}
              >
                <Plus />
              </UiButton>
            </Tooltip>
          </div>
          {styles !== null && (
            <Tooltip label={stylesLabel}>
              <UiButton
                type="button"
                className="iconButton webPill webStyles"
                aria-label={stylesLabel}
                aria-pressed={styles}
                data-state={styles ? "on" : "off"}
                onClick={toggleStyles}
              >
                <WandSparkles />
              </UiButton>
            </Tooltip>
          )}
          <Tooltip label={outsideLabel}>
            <UiButton
              type="button"
              className="iconButton webPill webOpenOutside"
              aria-label={outsideLabel}
              onClick={openOutside}
            >
              {opensSchoolWindow ? <AppWindow /> : <ExternalLink />}
            </UiButton>
          </Tooltip>
          {embedded && (
            <SchoolWebAccountCard site={site} page={page} onError={failed} />
          )}
        </form>
        {failure && (
          <ErrorBanner
            title={failure.text}
            onRetry={
              failure.retry ? () => setAttempt((count) => count + 1) : undefined
            }
          >
            {failure.text}
          </ErrorBanner>
        )}
        {embedded && (
          <SchoolWebNotices
            site={site}
            page={page}
            onError={failed}
            openAccounts={openAccounts}
          />
        )}
        <div className="webHost" ref={host}>
          {embedded ? (
            <SchoolWebPanel
              site={site}
              page={page}
              onError={failed}
              openAccounts={openAccounts}
            />
          ) : platform === "browser-preview" && frameable ? (
            <iframe
              key={`${site}:${targetUrl}`}
              title={t(siteName[site])}
              src={targetUrl}
              referrerPolicy="no-referrer"
              style={{
                zoom: resolvedZoom,
                width: `${100 / resolvedZoom}%`,
                height: `${100 / resolvedZoom}%`,
              }}
            />
          ) : (
            <div className="webFallback">
              <b>{t(siteName[site])}</b>
              <p>
                {t(
                  platform === "browser-preview"
                    ? "web.t2scholaDoesNotAllowEmbedding"
                    : desktopBridge
                      ? "web.thisBuildOpensSchoolPages"
                      : "web.schoolPagesNeedTheDesktop",
                )}
              </p>
              <UiButton className="button primary" onClick={openOutside}>
                {t("web.openSite", { site: t(siteName[site]) })}
                {!opensSchoolWindow && <ExternalCue />}
              </UiButton>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

/** Web with the records it shows (`platform/records`). */
export const Web = withRecords([], WebBody);
