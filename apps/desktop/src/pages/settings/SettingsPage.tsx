import type { Preference, SchoolSite } from "../../generated/persistence";
import { TitleRow } from "../../components/TitleRow";
import { notify as appNotify } from "../../components/notifications/notify";
import { settingsSection } from "../../app/routes";
import { Fragment, useEffect, useMemo, useState } from "react";
import { english, t, type MessageKey } from "../../i18n";
import type {
  AcademicProfile,
  ScheduledTask,
  StudyEnrollment,
  Workspace,
} from "../../lib/model";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import type { Section } from "../../lib/route-contract";
import type { Platform } from "../../platform/capabilities";

import { performAction } from "../../platform/actions";
import { resolveCapabilities } from "../../platform/capabilities";
import { workspaceActions } from "../../store/workspace";
import { SearchInput, UiButton } from "../../components/ui";
import { SettingsHeader } from "../../components/forms";
import { AcademicCalendarSettings } from "./AcademicCalendarSettings";
import { AgentSettings } from "./AgentSettings";
import { AppearanceSettings } from "./AppearanceSettings";
import { GeneralSettings } from "./GeneralSettings";
import { AutomationSettings } from "./AutomationSettings";
import { BackupSettings } from "./BackupSettings";
import { CloudBackups } from "./CloudBackups";
import { DataUpdatesSettings } from "./DataUpdatesSettings";
import { DeveloperSettings, useDeveloperMode } from "./DeveloperSettings";
import { DiagnosticsSettings } from "./DiagnosticsSettings";
import { FilesSettings } from "./FilesSettings";
import { NotificationSettings } from "./NotificationSettings";
import { forgetAccountSetup } from "../../platform/account-setup";
import { SchoolAccounts, type AccountSetup } from "./SchoolAccounts";
import { SiteStylesSettings } from "./SiteStylesSettings";
import { StudyProfileSettings } from "./StudyProfileSettings";
import {
  SETTING_ENTRIES,
  sectionLabel,
  sectionParent,
  sectionSupported,
  sectionTier,
  visibleSections,
  type SectionContext,
} from "./registry";
import "./settings.css";
import { withRecords, type ShellRecords } from "../../platform/records";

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
  const pages: SearchResult[] = visibleSections({ ...context, developer: true })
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
  runScheduledTask,
  refreshReferences,
  capabilitiesReady = true,
  accountSetup,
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
  runScheduledTask?: (task: ScheduledTask) => Promise<string>;
  /** Whether reference data can be checked now (the desktop app). */
  refreshReferences?: boolean;
  capabilitiesReady?: boolean;
  accountSetup: AccountSetup;
}) {
  const [developer, setDeveloper] = useDeveloperMode();
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState<{ id: string; at: number }>();
  const desktop = platform === "native-desktop";
  const context: SectionContext = {
    platform,
    developer,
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
  // Another section unmounts the account form. A hidden Settings page keeps
  // it, drafts included, so the form's own cleanup cannot tell the two apart.
  useEffect(() => {
    if (current !== "accounts") forgetAccountSetup();
  }, [current]);

  const open = (target: Section, id?: string) => {
    const locked =
      !developer &&
      (sectionTier(target) === "developer" ||
        (target === "developer" &&
          id !== undefined &&
          id !== "developer-mode"));
    if (locked) {
      notify(t("settings.main.turnOnDeveloperOptionsTo"));
      setSection("developer");
      setFocus({ id: "developer-mode", at: Date.now() });
    } else {
      setSection(target);
      if (id) setFocus({ id, at: Date.now() });
    }
    setQuery("");
  };

  // Search lands on the exact row: unfold it, scroll to it, flash it.
  useEffect(() => {
    if (!focus) return;
    const frame = requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>(
        `.settingsPane [data-setting="${focus.id}"]`,
      );
      if (!target) return;
      const folded = target.closest("details");
      if (folded) folded.open = true;
      target.scrollIntoView({ block: "center", behavior: "smooth" });
      target.classList.add("settingFlash");
      window.setTimeout(() => target.classList.remove("settingFlash"), 1600);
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
      <GeneralSettings data={data} update={update} />
    ) : current === "accounts" ? (
      <>
        <SettingsHeader title="settings.main.schoolAccounts" />
        <SchoolAccounts
          notify={notify}
          showLoginPage={showLoginPage}
          openSync={() => setSection("backup")}
          setup={accountSetup}
          show={(id) => setFocus({ id, at: Date.now() })}
        />
      </>
    ) : current === "study" ? (
      <StudyProfileSettings
        data={data}
        update={update}
        setStudyProfile={setStudyProfile}
        openSection={sectionSupported("calendar", context) ? open : undefined}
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
    ) : current === "sources" || current === "automation" ? (
      <DataUpdatesSettings
        data={data}
        update={update}
        platform={platform}
        refreshReferences={refreshReferences}
        tasks={
          <AutomationSettings
            data={data}
            mutate={mutate}
            runScheduledTask={runScheduledTask}
          />
        }
      />
    ) : current === "developer" ? (
      <DeveloperSettings
        data={data}
        saveAcademicProfile={saveAcademicProfile}
        developer={developer}
        setDeveloper={setDeveloper}
        notify={notify}
        desktop={desktop}
      />
    ) : current === "agent" ? (
      <AgentSettings data={data} update={update} notify={notify} />
    ) : current === "extensions" ? (
      <SiteStylesSettings change={customizeSite} />
    ) : current === "diagnostics" ? (
      <DiagnosticsSettings data={data} notify={notify} />
    ) : null;

  return (
    <div className="page settings">
      <div className="settingsNavColumn">
        <TitleRow nav>
          <h1>{t("common.settings")}</h1>
        </TitleRow>
        <nav
          className="settingsNav pageBody"
          aria-label={t("settings.main.settingsSections")}
        >
          <SearchInput
            className="settingsSearch"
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
            <div className="settingsResults" role="list">
              {results.length === 0 && (
                <span className="settingsNoResults">
                  {t("settings.main.noMatchingSettings")}
                </span>
              )}
              {results.map((result) => (
                <UiButton
                  key={`${result.section}:${result.id ?? ""}`}
                  role="listitem"
                  onClick={() => open(result.section, result.id)}
                >
                  <b>{t(result.title)}</b>
                  {result.id && (
                    <small>{t(sectionLabel(result.section))}</small>
                  )}
                </UiButton>
              ))}
            </div>
          ) : (
            <div className="settingsNavList">
              {sections.map((item, index) => (
                <Fragment key={item.id}>
                  {item.tier !== sections[index - 1]?.tier &&
                    item.tier !== "basic" && (
                      <span className="settingsNavGroup">
                        {t(
                          item.tier === "advanced"
                            ? "settings.main.advanced"
                            : "settings.main.developer",
                        )}
                      </span>
                    )}
                  <UiButton
                    className={
                      sectionParent(current) === item.id ? "active" : ""
                    }
                    aria-current={current === item.id ? "page" : undefined}
                    onClick={() => open(item.id)}
                  >
                    {t(item.label)}
                  </UiButton>
                </Fragment>
              ))}
            </div>
          )}
        </nav>
      </div>
      <div className="settingsPaneColumn">
        {/* The section names itself below; the row stays free to move
            the window. */}
        <TitleRow />
        <section className="settingsPane pageBody" key={current}>
          {page}
        </section>
      </div>
    </div>
  );
}

/** Settings with the records it shows (`platform/records`). */
export const Settings = withRecords(
  [
    "academicProfile",
    "exceptions",
    "scheduledTasks",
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
