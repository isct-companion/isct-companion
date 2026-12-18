import { errorText } from "../../lib/error-text";
import { EmptyState, Tooltip } from "../../components/ui";
import { Globe } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { schoolWebExit } from "../../platform/school-web-exit";
import { desktopBridge } from "../../platform/native";
import { useAppModalOpen } from "../../components/ui/modal-state";
import { ExternalCue, ExternalLink } from "../../components/ExternalLink";
import { t } from "../../i18n";
import {
  boundsOf,
  followBounds,
  SchoolWebAccountCard,
  SchoolWebNavigation,
  SchoolWebNotices,
  SchoolWebPanel,
  useSchoolWebPage,
} from "../school-web";
import { LmsIcon } from "./LmsIcon";
import { ReaderTools } from "../../components/files/ReaderPane";

/** Each mounted reader presents the LMS view as a surface of its own. */
let readers = 0;

/** The LMS site's view, shown in this reader's pane while it is open. */
export function OfficialLmsView({
  url,
  active: visible,
  available,
  openAccounts,
}: {
  url: string;
  active: boolean;
  available: boolean;
  openAccounts?: () => void;
}) {
  // The native view draws above every HTML overlay, so it hides while a
  // confirmation asks and returns to the same page afterwards.
  const confirming = useAppModalOpen();
  const active = visible && !confirming;
  const host = useRef<HTMLDivElement>(null);
  const [surface] = useState(() => `reader-${++readers}`);
  /** The URL this reader has gone to; showing it again is a return. */
  const opened = useRef<string | undefined>(undefined);
  const [status, setStatus] = useState(() => t("lms.openingLMS"));
  const page = useSchoolWebPage(
    available && visible ? "science-lms" : undefined,
  );
  const location = page?.url ?? url;
  useEffect(() => {
    if (!active || !available || !desktopBridge) return;
    let disposed = false;
    // Set once the native view is open; bounds follow it from then on.
    let ready = false;
    void (async () => {
      await schoolWebExit.settled();
      if (disposed) return;
      // Coming back to the activity finds it as it was left, popups and a
      // form in progress included, unless another surface showed the view
      // meanwhile; Core decides.
      await desktopBridge!.openSchoolSite(
        "science-lms",
        boundsOf(host.current),
        surface,
        opened.current === url ? { kind: "return", url } : { kind: "go", url },
      );
      opened.current = url;
      ready = true;
      if (!disposed) setStatus("");
    })().catch((error) => {
      if (!disposed) setStatus(errorText(error));
    });
    const stop = followBounds(
      () => host.current,
      () => ready,
    );
    return () => {
      disposed = true;
      stop();
      // Core takes the view off screen only if this reader still shows it.
      void desktopBridge?.leaveSchoolWeb?.(surface).catch(() => undefined);
    };
  }, [url, active, available, surface]);
  const shown = new URL(location);
  const failed = (error: unknown) => setStatus(errorText(error));
  return (
    <>
      {/* The page's address and the browser's own controls, in the reader's
          tool row as a file's tools are. */}
      <ReaderTools>
        <div className="lmsSourceBar lmsFileToolbar lmsWebToolbar">
          <div className="lmsWebAddress" title={location}>
            <span>{shown.hostname}</span>
            {shown.pathname !== "/" && <small>{shown.pathname}</small>}
          </div>
          <div className="lmsFileActions">
            {available && (
              <SchoolWebAccountCard
                site="science-lms"
                page={page}
                onError={failed}
              />
            )}
            {available && (
              <SchoolWebNavigation
                site="science-lms"
                page={page}
                icons={{
                  back: <LmsIcon name="back" size={15} />,
                  forward: <LmsIcon name="back" size={15} />,
                  reload: <LmsIcon name="refresh" size={15} />,
                }}
                className={{ back: "", forward: "lmsWebForward", reload: "" }}
                onError={failed}
              />
            )}
            <Tooltip label={t("common.openInBrowser")}>
              <ExternalLink
                href={location}
                aria-label={t("common.openInBrowser")}
              >
                <LmsIcon name="external" size={15} />
              </ExternalLink>
            </Tooltip>
          </div>
        </div>
      </ReaderTools>
      {available && visible && (
        <SchoolWebNotices
          site="science-lms"
          page={page}
          onError={failed}
          openAccounts={openAccounts}
        />
      )}
      <div className="lmsOfficialHost" ref={host}>
        {!available ? (
          <EmptyState
            icon={Globe}
            action={
              <ExternalLink href={url}>
                {t("lms.openLMSInBrowser")}
                <ExternalCue />
              </ExternalLink>
            }
          >
            {t("lms.theDesktopAppOpensThe")}
          </EmptyState>
        ) : (
          <>
            {status && <p role="status">{status}</p>}
            {visible && (
              <SchoolWebPanel
                site="science-lms"
                page={page}
                onError={failed}
                openAccounts={openAccounts}
              />
            )}
          </>
        )}
      </div>
    </>
  );
}
