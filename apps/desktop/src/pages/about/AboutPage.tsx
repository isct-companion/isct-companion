import type { ProjectLink } from "../../generated/persistence";
import { failureText } from "../../api/native-error";
import {
  GitBranch,
  Globe,
  Heart,
  MessageSquareText,
  type LucideIcon,
} from "lucide-react";
import { useState, type ComponentProps } from "react";
import { TitleRow } from "../../components/TitleRow";
import { Button, Switch } from "@mantine/core";
import { ErrorBanner, InfoTip } from "../../components/ui";
import { ExternalCue } from "../../components/ExternalLink";
import { openExternalUrl } from "../../platform/external-url";
import { useResetGuide } from "../../features/guide/guide";
import { desktopBridge } from "../../api/native";
import { lastInstallText } from "../../lib/app-update-text";
import { useAppUpdate } from "../../stores/app-update";
import { workspaceStore } from "../../stores/workspace";
import type { Workspace } from "../../lib/model";
import i18n, { t, type MessageKey } from "../../i18n";
import { IconToy } from "./IconToy";
import {
  ABOUT_SHEETS,
  AboutSheetDialog,
  sheetTitle,
  type AboutSheet,
} from "./AboutSheets";
import styles from "./about.module.scss";
import forms from "../../components/forms.module.scss";
import frame from "../../components/page.module.scss";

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
}: Omit<ComponentProps<"button">, "color"> & {
  id: string;
  label: string;
  icon: LucideIcon;
  external?: boolean;
}) {
  return (
    <Button
      {...props}
      variant="default"
      radius="xl"
      className={styles.aboutLink}
      data-setting={id}
      leftSection={<Icon size={15} aria-hidden strokeWidth={1.9} />}
      rightSection={external && <ExternalCue />}
    >
      {label}
    </Button>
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
    <div className={frame.page}>
      <TitleRow nav />
      <div className={styles.aboutCanvas}>
        <div className={styles.aboutLayout}>
          <section className={styles.aboutIntro}>
            <p className={styles.aboutEyebrow}>{t("settings.main.about")}</p>
            <h1 className={styles.aboutName}>
              Isct<span className={styles.aboutMark}>Companion</span>
            </h1>
            <p className={styles.aboutTagline}>{t("about.tagline")}</p>
            <p className={styles.aboutUnofficial}>{t("about.unofficial")}</p>

            {desktopBridge?.checkAppUpdate && (
              <div
                className={styles.aboutUpdate}
                data-setting="updates"
                role="group"
                aria-label={t("settings.about.appUpdates")}
              >
                <div className={styles.aboutUpdateLine}>
                  {status?.phase === "available" ? (
                    <Button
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
                    </Button>
                  ) : status?.phase === "ready" ? (
                    <Button
                      onClick={async () => {
                        await workspaceStore.flush();
                        await desktopBridge?.installAppUpdate?.();
                      }}
                    >
                      {t("settings.about.installAndQuit")}
                    </Button>
                  ) : (
                    <Button
                      variant="light"
                      disabled={pending}
                      onClick={() => void check()}
                    >
                      {t("settings.about.checkForUpdates")}
                    </Button>
                  )}
                  <span
                    className={styles.aboutStatus}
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
            <div className={styles.aboutPrefs}>
              {desktopBridge?.checkAppUpdate && (
                <span data-setting="update-checks">
                  <Switch
                    className={forms.settingSwitch}
                    label={t("appUpdate.checkAutomatically")}
                    checked={data.settings.appUpdateChecks ?? true}
                    onChange={({ currentTarget: { checked: value } }) =>
                      update((draft) => {
                        draft.settings.appUpdateChecks = value;
                        return draft;
                      })
                    }
                  />
                </span>
              )}
              {desktopBridge?.checkAppUpdate && (
                <span
                  className={styles.aboutPref}
                  data-setting="automatic-updates"
                >
                  <Switch
                    className={forms.settingSwitch}
                    label={t("settings.about.automaticUpdates")}
                    checked={data.settings.automaticAppUpdates ?? false}
                    disabled={!status?.signedUpdates}
                    onChange={({ currentTarget: { checked: value } }) => {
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
              <Button
                variant="subtle"
                data-setting="guide"
                onClick={resetGuide}
              >
                {t("settings.main.showWelcomeAndTipsAgain")}
              </Button>
            </div>
            {status && !status.signedUpdates && (
              <p className={styles.aboutNote}>
                {t("settings.about.automaticInstallationRequiresAnUpdate")}
              </p>
            )}

            <p className={styles.aboutMeta}>
              <span>
                {t("settings.about.version")}{" "}
                <b>{releaseVersion(__APP_VERSION__)}</b>
              </span>
              <span>{t("about.meta")}</span>
            </p>

            <nav className={styles.aboutLinks}>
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
            <nav className={styles.aboutMore}>
              {ABOUT_SHEETS.map((id) => (
                <Button
                  variant="subtle"
                  key={id}
                  data-setting={id}
                  aria-haspopup="dialog"
                  onClick={() => setSheet(id)}
                >
                  {sheetTitle(id)}
                </Button>
              ))}
            </nav>
          </section>
          <IconToy className={styles.aboutToy} />
        </div>
      </div>
      <AboutSheetDialog sheet={sheet} onClose={() => setSheet(null)} />
    </div>
  );
}
