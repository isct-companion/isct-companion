import { failureText } from "../../platform/native-error";
import {
  GitBranch,
  Globe,
  Heart,
  MessageSquareText,
  type LucideIcon,
} from "lucide-react";
import { useState, type ComponentProps } from "react";
import { TitleRow } from "../../components/TitleRow";
import { ErrorBanner, InfoTip, Switch, UiButton } from "../../components/ui";
import { ExternalCue } from "../../components/ExternalLink";
import { openExternalUrl } from "../../platform/external-url";
import { useResetGuide } from "../../components/guide";
import { desktopBridge } from "../../platform/native";
import type { ProjectLink } from "../../platform/desktop-bridge";
import { lastInstallText } from "../../lib/app-update-text";
import { useAppUpdate } from "../../store/app-update";
import { workspaceStore } from "../../store/workspace";
import type { Workspace } from "../../lib/model";
import i18n, { t, type MessageKey } from "../../i18n";
import { IconToy } from "./IconToy";
import {
  ABOUT_SHEETS,
  AboutSheetDialog,
  sheetTitle,
  type AboutSheet,
} from "./AboutSheets";
import "./about.css";

/** Opens one of the project's pages (Core keeps the addresses) in the
 * system browser. */
const browse = (link: ProjectLink) => () =>
  void desktopBridge?.openProjectLink(link).catch(() => undefined);

/** A chip that opens a page, marked when that page is in the system browser. */
function LinkChip({
  id,
  label,
  icon: Icon,
  external,
  ...props
}: ComponentProps<typeof UiButton> & {
  id: string;
  label: string;
  icon: LucideIcon;
  external?: boolean;
}) {
  return (
    <UiButton {...props} className="aboutLink" data-setting={id}>
      <Icon aria-hidden strokeWidth={1.9} />
      <span>
        {label}
        {external && <ExternalCue />}
      </span>
    </UiButton>
  );
}

/** The release part of the version; what a development build adds to it
 * (`-dev.<time>+<commit>`) is left to the technical details. */
const releaseVersion = (version: string) => version.split(/[-+]/)[0];

/** The app itself: its name and version, what it is and that it is
 * unofficial, updates, where it lives and how to support it; where its data
 * comes from, privacy, licenses and the technical details open over it. A
 * page of its own, under Settings in the rail. */
export function About({
  data,
  update,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
}) {
  const { status, pending, check, download } = useAppUpdate();
  const resetGuide = useResetGuide();
  const [sheet, setSheet] = useState<AboutSheet | null>(null);
  // Idle has no status line: the button beside it already says it.
  const labels = {
    checking: "settings.about.checkingForUpdates",
    current: "settings.about.youreUpToDate",
    available: "settings.about.updateAvailable",
    downloading: "settings.about.downloadingUpdate",
    ready: "settings.about.updateReadyToInstall",
    error: "settings.about.updateCheckFailed",
  } satisfies Record<string, MessageKey>;
  const phase =
    pending && (!status || ["idle", "current", "error"].includes(status.phase))
      ? "checking"
      : (status?.phase ?? "idle");
  const megabytes = (bytes: number) => (bytes / 1024 / 1024).toFixed(1);
  const progress =
    status?.phase === "downloading" && status.progress
      ? ` · ${megabytes(status.progress.downloaded)}${
          status.progress.total ? ` / ${megabytes(status.progress.total)}` : ""
        } MB`
      : "";
  return (
    <div className="page">
      <TitleRow nav />
      <div className="aboutCanvas">
        <div className="aboutLayout">
          <section className="aboutIntro">
            <p className="aboutEyebrow">{t("settings.main.about")}</p>
            <h1 className="aboutName">
              Isct<span className="aboutMark">Companion</span>
            </h1>
            <p className="aboutTagline">{t("about.tagline")}</p>
            <p className="aboutUnofficial">{t("about.unofficial")}</p>

            {desktopBridge?.checkAppUpdate && (
              <div
                className="aboutUpdate"
                data-setting="updates"
                role="group"
                aria-label={t("settings.about.appUpdates")}
              >
                <div className="aboutUpdateLine">
                  {status?.phase === "available" ? (
                    <UiButton
                      className="button primary"
                      onClick={() => {
                        if (status.signedUpdates && status.version)
                          void download(status.version);
                        else
                          void openExternalUrl(status.releaseUrl).catch(
                            () => undefined,
                          );
                      }}
                    >
                      {t(
                        status.signedUpdates
                          ? "settings.about.downloadUpdate"
                          : "settings.about.downloadFromReleases",
                      )}
                      {!status.signedUpdates && <ExternalCue />}
                    </UiButton>
                  ) : status?.phase === "ready" ? (
                    <UiButton
                      className="button primary"
                      onClick={async () => {
                        await workspaceStore.flush();
                        await desktopBridge?.installAppUpdate?.();
                      }}
                    >
                      {t("settings.about.installAndQuit")}
                    </UiButton>
                  ) : (
                    <UiButton
                      className="button"
                      disabled={pending}
                      onClick={() => void check()}
                    >
                      {t("settings.about.checkForUpdates")}
                    </UiButton>
                  )}
                  <span
                    className="aboutStatus"
                    role="status"
                    data-phase={phase}
                  >
                    {phase !== "idle" && t(labels[phase])}
                    {status?.version ? ` · ${status.version}` : ""}
                    {progress}
                    {status?.phase === "error" && status.failure
                      ? ` · ${failureText(status.failure)}`
                      : ""}
                  </span>
                </div>
              </div>
            )}
            {status?.lastInstall &&
              status.lastInstall.outcome !== "installed" && (
                <ErrorBanner
                  onRetry={() =>
                    void (status.version ? download(status.version) : check())
                  }
                >
                  {lastInstallText(status.lastInstall)}
                </ErrorBanner>
              )}
            <div className="aboutPrefs">
              {desktopBridge?.checkAppUpdate && (
                <span data-setting="update-checks">
                  <Switch
                    className="settingSwitch"
                    label={t("appUpdate.checkAutomatically")}
                    checked={data.settings.appUpdateChecks ?? true}
                    onCheckedChange={(value) =>
                      update((draft) => {
                        draft.settings.appUpdateChecks = value;
                        return draft;
                      })
                    }
                  />
                </span>
              )}
              {desktopBridge?.checkAppUpdate && (
                <span className="aboutPref" data-setting="automatic-updates">
                  <Switch
                    className="settingSwitch"
                    label={t("settings.about.automaticUpdates")}
                    checked={data.settings.automaticAppUpdates ?? false}
                    disabled={!status?.signedUpdates}
                    onCheckedChange={(value) => {
                      update((draft) => {
                        draft.settings.automaticAppUpdates = value;
                        return draft;
                      });
                      // Turned on with a release already found: fetch it now
                      // rather than at Core's next check.
                      if (
                        value &&
                        status?.phase === "available" &&
                        status.version
                      )
                        void download(status.version);
                    }}
                  />
                  <InfoTip label={t("settings.about.automaticUpdates")}>
                    {t("settings.about.downloadInTheBackgroundAnd")}
                  </InfoTip>
                </span>
              )}
              <UiButton
                className="textButton"
                data-setting="guide"
                onClick={resetGuide}
              >
                {t("settings.main.showWelcomeAndTipsAgain")}
              </UiButton>
            </div>
            {status && !status.signedUpdates && (
              <p className="aboutNote">
                {t("settings.about.automaticInstallationRequiresAnUpdate")}
              </p>
            )}

            <p className="aboutMeta">
              <span>
                {t("settings.about.version")}{" "}
                <b>{releaseVersion(__APP_VERSION__)}</b>
              </span>
              <span>{t("about.meta")}</span>
            </p>

            <nav className="aboutLinks">
              <LinkChip
                id="website"
                label={t("about.website")}
                icon={Globe}
                external
                onClick={browse("website")}
              />
              <LinkChip
                id="github"
                label={t("about.source")}
                icon={GitBranch}
                external
                onClick={browse("source")}
              />
              <LinkChip
                id="feedback"
                label={t("about.feedback")}
                icon={MessageSquareText}
                onClick={() =>
                  void desktopBridge?.openFeedbackForm("general", i18n.language)
                }
              />
              <LinkChip
                id="sponsor"
                label={t("about.sponsor")}
                icon={Heart}
                external
                onClick={browse("sponsor")}
              />
            </nav>
            {/* The pages a student rarely needs, as quiet text links: the
                technical details keep build hashes off the page itself. */}
            <nav className="aboutMore">
              {ABOUT_SHEETS.map((id) => (
                <UiButton
                  key={id}
                  className="textButton"
                  data-setting={id}
                  aria-haspopup="dialog"
                  onClick={() => setSheet(id)}
                >
                  {sheetTitle(id)}
                </UiButton>
              ))}
            </nav>
          </section>
          <IconToy className="aboutToy" />
        </div>
      </div>
      <AboutSheetDialog sheet={sheet} onClose={() => setSheet(null)} />
    </div>
  );
}
