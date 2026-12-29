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
import { Button, Group, Stack, Switch, Text, Title } from "@mantine/core";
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
  tone = "accent",
  ...props
}: Omit<ComponentProps<"button">, "color"> & {
  id: string;
  label: string;
  icon: LucideIcon;
  external?: boolean;
  tone?: "accent" | "danger";
}) {
  return (
    <Button
      {...props}
      variant="default"
      radius="xl"
      data-setting={id}
      leftSection={<Icon size={14} color={`var(--${tone})`} aria-hidden />}
      rightSection={external && <ExternalCue />}
    >
      {label}
    </Button>
  );
}

/** The release part of the version; what a development build adds to it
 * (`-dev.<time>+<commit>`) is left to the technical details. */
const releaseVersion = (version: string) => version.split(/[-+]/)[0];

const PHASE_COLOR: Record<string, "accent" | "danger" | undefined> = {
  available: "accent",
  ready: "accent",
  error: "danger",
};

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
    <Stack variant="column" gap={0}>
      <TitleRow nav />
      <div className={styles.aboutCanvas}>
        <div className={styles.aboutLayout}>
          <section className={styles.aboutIntro}>
            <Text fw={600} c="muted">
              {t("settings.main.about")}
            </Text>
            <Title order={1} className={styles.aboutName}>
              Isct<span className={styles.aboutMark}>Companion</span>
            </Title>
            <Text size="lg" c="muted" className={styles.aboutTagline}>
              {t("about.tagline")}
            </Text>
            <Text size="sm" c="muted" mt="space2">
              {t("about.unofficial")}
            </Text>

            {desktopBridge?.checkAppUpdate && (
              <Group
                wrap="nowrap"
                className={styles.aboutUpdate}
                data-setting="updates"
                role="group"
                aria-label={t("settings.about.appUpdates")}
              >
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
                <Text
                  size="sm"
                  lh={1.4}
                  c={PHASE_COLOR[phase] ?? "muted"}
                  flex={1}
                  miw={0}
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
                </Text>
              </Group>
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
            <Group mt="space7">
              {desktopBridge?.checkAppUpdate && (
                <Switch
                  wrapperProps={{ "data-setting": "update-checks" }}
                  label={t("appUpdate.checkAutomatically")}
                  checked={data.settings.appUpdateChecks ?? true}
                  onChange={({ currentTarget: { checked: value } }) =>
                    update((draft) => {
                      draft.settings.appUpdateChecks = value;
                      return draft;
                    })
                  }
                />
              )}
              {desktopBridge?.checkAppUpdate && (
                <Group gap="space2" data-setting="automatic-updates">
                  <Switch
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
                </Group>
              )}
              <Button
                variant="subtle"
                data-setting="guide"
                onClick={resetGuide}
              >
                {t("settings.main.showWelcomeAndTipsAgain")}
              </Button>
            </Group>
            {status && !status.signedUpdates && (
              <Text size="sm" c="muted" mt="space3">
                {t("settings.about.automaticInstallationRequiresAnUpdate")}
              </Text>
            )}

            <Group
              align="baseline"
              fz="sm"
              c="muted"
              className={styles.aboutMeta}
            >
              <span>
                {t("settings.about.version")}{" "}
                <Text component="span" inherit c="ink" fw={600}>
                  {releaseVersion(__APP_VERSION__)}
                </Text>
              </span>
              <span>{t("about.meta")}</span>
            </Group>

            <Group
              component="nav"
              gap="space3"
              mt="space7"
              pt="space7"
              className={styles.aboutLinks}
            >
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
                tone="danger"
                external
                onClick={browse("sponsor")}
              />
            </Group>
            {/* The pages a student rarely needs, as quiet text links: the
                technical details keep build hashes off the page itself. */}
            <Group component="nav" gap="space2" mt="space4">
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
            </Group>
          </section>
          <IconToy className={styles.aboutToy} />
        </div>
      </div>
      <AboutSheetDialog sheet={sheet} onClose={() => setSheet(null)} />
    </Stack>
  );
}
