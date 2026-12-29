// First: a section's own rules come after the page's.
import styles from "./settings.module.scss";
import type { Preference, SchoolSite } from "../../generated/persistence";
import { TitleRow } from "../../components/TitleRow";
import { notify as appNotify } from "../../stores/notifications";
import { settingsSection } from "./registry";
import { useEffect, useMemo, useState } from "react";
import { flushSync } from "react-dom";
import { english, t, type MessageKey } from "../../i18n";
import type {
  AcademicProfile,
  StudyEnrollment,
  Workspace,
} from "../../lib/model";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import type { Section } from "../../lib/route-contract";
import type { Platform } from "../../api/capabilities";

import { performAction } from "../../api/actions";
import { resolveCapabilities } from "../../api/capabilities";
import { scheduleQuery } from "../../api/core-query";
import { workspaceActions } from "../../stores/workspace";
import { EmptyState, Group, NavLink, Stack, Text } from "@mantine/core";
import { Search } from "lucide-react";
import { SearchInput } from "../../components/ui";
import { SettingsHeader, SettingsTitleHost } from "./parts";
import { AcademicCalendarSettings } from "./AcademicCalendarSettings";
import { AgentSettings } from "./AgentSettings";
import { AppearanceSettings } from "./AppearanceSettings";
import { GeneralSettings } from "./GeneralSettings";
import { ClassTimesSettings } from "./ClassTimesSettings";
import { BackupSettings } from "./BackupSettings";
import { CloudBackups } from "./CloudBackups";
import { DataUpdatesSettings } from "./DataUpdatesSettings";
import { DiagnosticsSettings } from "./DiagnosticsSettings";
import { FilesSettings } from "./FilesSettings";
import { NotificationSettings } from "./NotificationSettings";
import { SchoolAccounts } from "./SchoolAccounts";
import { SiteStylesSettings } from "./SiteStylesSettings";
import { StudyProfileSettings } from "./StudyProfileSettings";
import {
  SETTING_ENTRIES,
  sectionLabel,
  sectionParent,
  sectionSupported,
  visibleSections,
  type SectionContext,
  type SectionTier,
} from "./registry";
import { withRecords, type ShellRecords } from "../../api/records";

type Update = (f: (d: Workspace) => Workspace) => void;

type SearchResult = {
  section: Section;
  id?: string;
  title: MessageKey;
};

function searchSettings(
  query: string,
  context: SectionContext,
): SearchResult[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const matches = (text: string) => {
    const haystack = text.toLowerCase();
    return words.every((word) => haystack.includes(word));
  };
  const supported = (section: Section) => sectionSupported(section, context);
  const pages: SearchResult[] = visibleSections(context)
    .filter((section) =>
      matches(`${english(section.label)} ${t(section.label)}`),
    )
    .map((section) => ({ section: section.id, title: section.label }));
  const settings: SearchResult[] = SETTING_ENTRIES.filter(
    (entry) =>
      supported(entry.section) &&
      (entry.available?.() ?? true) &&
      matches(
        `${english(entry.title)} ${t(entry.title)} ${english(sectionLabel(entry.section))} ${t(sectionLabel(entry.section))} ${entry.terms ?? ""}`,
      ),
  ).map((entry) => ({
    section: entry.section,
    id: entry.id,
    title: entry.title,
  }));
  return [...pages, ...settings].slice(0, 12);
}

function SettingsBody({
  platform,
  data,
  mutate,
  update,
  saveAcademicProfile,
  caps,
  section,
  setSection,
  notify,
  showLoginPage,
  refreshReferences,
  capabilitiesReady = true,
}: {
  platform: Platform;
  data: ShellRecords;
  mutate: (intent: WorkspaceIntent) => Promise<unknown>;
  /** Preferences and device state. */
  update: Update;
  saveAcademicProfile: (
    shown: AcademicProfile,
    edited: AcademicProfile,
  ) => Promise<unknown>;
  caps: ReturnType<typeof resolveCapabilities>;
  section: Section;
  setSection: (s: Section) => void;
  notify: (s: string) => void;
  /** Shows a school site on the Web page; `unsigned` opens its start page
   * without signing in. */
  showLoginPage: (
    site: SchoolSite,
    options?: { unsigned: true } | { otpUsername: string },
  ) => void;
  /** Whether reference data can be checked now (the desktop app). */
  refreshReferences?: boolean;
  capabilitiesReady?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<{ id: string; at: number }>();
  const [titleHost, setTitleHost] = useState<HTMLElement | null>(null);
  const desktop = platform === "native-desktop";
  const context: SectionContext = {
    platform,
    extensionsAvailable:
      desktop &&
      (!capabilitiesReady ||
        caps["site-customization"].support === "supported"),
  };
  const sections = visibleSections(context);
  const results = useMemo(
    () => searchSettings(query, context),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [query, platform, context.extensionsAvailable, data.settings.locale],
  );
  const current = settingsSection(section, context);
  useEffect(() => {
    if (section === "extensions" && !capabilitiesReady) return;
    if (current !== section) setSection(current);
  }, [current, section, setSection, capabilitiesReady]);

  const open = (target: Section, id?: string) => {
    setSection(target);
    if (id) setFocus({ id, at: Date.now() });
    setQuery("");
  };

  // Search lands on the exact row: unfold it, scroll to it, flash it.
  useEffect(() => {
    if (!focus) return;
    const frame = requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>(
        `[data-settings-pane] [data-setting="${focus.id}"]`,
      );
      if (!target) return;
      // Unfolded before the scroll, which needs the row laid out.
      flushSync(() =>
        target
          .closest("[data-disclosure]")
          ?.querySelector<HTMLElement>(':scope > [aria-expanded="false"]')
          ?.click(),
      );
      target.scrollIntoView({ block: "center", behavior: "smooth" });
      target.classList.add(styles.settingFlash!);
      window.setTimeout(
        () => target.classList.remove(styles.settingFlash!),
        1600,
      );
    });
    return () => cancelAnimationFrame(frame);
  }, [focus, current]);

  const setStudyProfile = (
    admissionYear: number | undefined,
    studyEnrollments: StudyEnrollment[],
  ) => {
    try {
      return workspaceActions
        .setStudyProfile(admissionYear, studyEnrollments)
        .then(() => undefined);
    } catch (error) {
      return Promise.reject(error);
    }
  };
  const saveProfile = async (shown: AcademicProfile, edited: AcademicProfile) =>
    saveAcademicProfile(
      shown,
      await scheduleQuery({
        kind: "validateAcademicProfile",
        profile: edited,
      }),
    );
  const customizeSite = (change: Preference) =>
    performAction("customize-school-site", platform, () =>
      mutate({ kind: "setPreferences", changes: [change] }),
    ).then(
      () => true,
      (error) => {
        appNotify.error(error);
        return false;
      },
    );

  const page =
    current === "general" ? (
      <GeneralSettings
        data={data}
        update={update}
        caps={caps}
        notify={notify}
      />
    ) : current === "accounts" ? (
      <>
        <SettingsHeader title="settings.main.schoolAccounts" />
        <SchoolAccounts
          notify={notify}
          showLoginPage={showLoginPage}
          openSync={() => setSection("backup")}
        />
      </>
    ) : current === "study" ? (
      <StudyProfileSettings
        data={data}
        update={update}
        setStudyProfile={setStudyProfile}
        openSection={sectionSupported("calendar", context) ? open : undefined}
        classTimes={sectionSupported("class-times", context)}
      />
    ) : current === "notifications" ? (
      <NotificationSettings
        data={data}
        update={update}
        caps={caps}
        notify={notify}
      />
    ) : current === "calendar" ? (
      <AcademicCalendarSettings
        data={data}
        mutate={mutate}
        notify={notify}
        readOnly={!desktop}
        refreshReferences={refreshReferences}
        saveProfile={saveProfile}
        back={() => open("study")}
      />
    ) : current === "class-times" ? (
      <ClassTimesSettings
        profile={data.academicProfile}
        save={saveProfile}
        notify={notify}
        back={() => open("study")}
      />
    ) : current === "appearance" ? (
      <AppearanceSettings data={data} update={update} />
    ) : current === "files" ? (
      <FilesSettings data={data} update={update} />
    ) : current === "backup" ? (
      <BackupSettings
        data={data}
        caps={caps}
        notify={notify}
        openBackups={() => open("cloud-backups")}
      />
    ) : current === "cloud-backups" ? (
      <CloudBackups
        data={data}
        caps={caps}
        notify={notify}
        back={() => open("backup")}
      />
    ) : current === "sources" ? (
      <DataUpdatesSettings
        data={data}
        update={update}
        platform={platform}
        refreshReferences={refreshReferences}
      />
    ) : current === "agent" ? (
      <AgentSettings data={data} update={update} notify={notify} />
    ) : current === "extensions" ? (
      <SiteStylesSettings change={customizeSite} />
    ) : current === "diagnostics" ? (
      <DiagnosticsSettings data={data} notify={notify} />
    ) : null;

  const sectionLinks = (tier: SectionTier) =>
    sections
      .filter((item) => item.tier === tier)
      .map((item) => (
        <NavLink
          key={item.id}
          component="button"
          active={sectionParent(current) === item.id}
          aria-current={current === item.id ? "page" : undefined}
          label={t(item.label)}
          leftSection={<item.icon size={16} aria-hidden />}
          onClick={() => open(item.id)}
        />
      ));

  return (
    <Group gap={0} align="stretch" wrap="nowrap" flex={1} miw={0} mih={0}>
      <Stack gap={0} mih={0} className={styles.settingsNavColumn}>
        <TitleRow nav>
          <h1>{t("common.settings")}</h1>
        </TitleRow>
        <Stack
          component="nav"
          gap="space7"
          flex={1}
          mih={0}
          px="space3"
          py="space4"
          aria-label={t("settings.main.settingsSections")}
        >
          <SearchInput
            value={query}
            placeholder={t("settings.main.searchSettings")}
            aria-label={t("settings.main.searchSettings")}
            onChange={setQuery}
            onKeyDown={(event) => {
              if (event.key === "Enter" && results[0])
                open(results[0].section, results[0].id);
            }}
          />
          {query.trim() ? (
            <Stack gap="space1" className={styles.settingsNavList} role="list">
              {results.length === 0 && (
                <EmptyState
                  size="sm"
                  icon={<Search />}
                  description={t("settings.main.noMatchingSettings")}
                />
              )}
              {results.map((result) => (
                <NavLink
                  key={`${result.section}:${result.id ?? ""}`}
                  component="button"
                  role="listitem"
                  label={t(result.title)}
                  description={result.id && t(sectionLabel(result.section))}
                  onClick={() => open(result.section, result.id)}
                />
              ))}
            </Stack>
          ) : (
            <Stack gap="space1" className={styles.settingsNavList}>
              {sectionLinks("basic")}
              <Text
                size="sm"
                fw={600}
                c="muted"
                px="space6"
                mt="space8"
                mb="space1"
              >
                {t("settings.main.advanced")}
              </Text>
              {sectionLinks("advanced")}
            </Stack>
          )}
        </Stack>
      </Stack>
      <Stack gap={0} flex={1} miw={0} mih={0}>
        <TitleRow>
          {/* In line with the page under it. */}
          <Group
            gap="space3"
            wrap="nowrap"
            flex={1}
            miw={0}
            ps="space6"
            ref={setTitleHost}
          />
        </TitleRow>
        <SettingsTitleHost.Provider value={titleHost}>
          <section
            className={styles.settingsPane}
            data-settings-pane
            key={current}
          >
            {page}
          </section>
        </SettingsTitleHost.Provider>
      </Stack>
    </Group>
  );
}

/** Settings with the records it shows (`api/records`). */
export const Settings = withRecords(
  [
    "academicProfile",
    "exceptions",
    "subscriptions",
    "intensiveSchedules",
    "importStatus",
    "syncStatus",
    "logs",
    "classGroups",
    "courses",
    "events",
    "academicCalendar",
  ],
  SettingsBody,
);
