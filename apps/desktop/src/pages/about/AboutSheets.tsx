import type { ProjectLink } from "../../generated/persistence";
import { useEffect, useState, type ReactNode } from "react";
import { Button } from "@mantine/core";
import { Disclosure, Modal } from "../../components/ui";
import { ExternalCue } from "../../components/ExternalLink";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import { applicationLogs } from "../../platform/application-logs";
import { desktopBridge } from "../../platform/native";
import styles from "./about.module.scss";

/** The About page's secondary pages, each a dialog over it so the page itself
 * keeps fitting the pane. The same four pages are rows on iOS and Android. */
export type AboutSheet = "sources" | "privacy" | "licenses" | "details";

export const ABOUT_SHEETS: readonly AboutSheet[] = [
  "sources",
  "privacy",
  "licenses",
  "details",
];

export const sheetTitle = (sheet: AboutSheet) =>
  t(
    (
      {
        sources: "about.sources.title",
        privacy: "about.privacy.title",
        licenses: "about.license",
        details: "about.details.title",
      } as const
    )[sheet],
  );

const openLink = (link: ProjectLink) => () =>
  void desktopBridge?.openProjectLink(link).catch(() => undefined);

/** A page of Core's list, opened in the system browser. */
function LinkButton({ link, label }: { link: ProjectLink; label: string }) {
  return (
    <Button variant="subtle" data-link={link} onClick={openLink(link)}>
      {label}
      <ExternalCue />
    </Button>
  );
}

export function AboutSheetDialog({
  sheet,
  onClose,
}: {
  sheet: AboutSheet | null;
  onClose: () => void;
}) {
  return (
    <Modal
      opened={sheet !== null}
      onClose={onClose}
      title={sheet && sheetTitle(sheet)}
      size={sheet === "licenses" ? "lg" : "md"}
    >
      <div className={styles.aboutSheet} data-sheet={sheet ?? undefined}>
        {sheet === "sources" && <Sources />}
        {sheet === "privacy" && <Privacy />}
        {sheet === "licenses" && <Licenses />}
        {sheet === "details" && <Details />}
      </div>
    </Modal>
  );
}

const Actions = ({ children }: { children: ReactNode }) => (
  <div className={styles.aboutSheetActions}>{children}</div>
);

function Sources() {
  return (
    <>
      <p>{t("about.sources.school")}</p>
      <p>{t("about.sources.isctData")}</p>
      <p className={styles.aboutSheetNote}>
        {t("dataNotice.muchOfThisDataIs")}
      </p>
      <Actions>
        <LinkButton link="data" label={t("about.sources.open")} />
      </Actions>
    </>
  );
}

function Privacy() {
  return (
    <>
      <p>{t("about.privacy.device")}</p>
      <p>{t("about.privacy.credentials")}</p>
      <p>{t("about.privacy.backup")}</p>
      <p>{t("about.privacy.noServer")}</p>
      <Actions>
        <LinkButton link="privacy" label={t("settings.main.privacyPolicy")} />
      </Actions>
    </>
  );
}

/** What the build's notices plugin writes (scripts/desktop/third-party-notices.mjs):
 * each component names its license texts by index into `texts`. */
type Notices = {
  components: {
    name: string;
    version?: string;
    license: string;
    url?: string;
    texts: number[];
  }[];
  texts: string[];
};

/** The notices the release build ships beside the app; a development server
 * has none, and answers with its index page instead. */
async function readNotices(): Promise<Notices | null> {
  try {
    const response = await fetch(
      new URL("third-party-notices.json", document.baseURI),
    );
    return response.ok ? ((await response.json()) as Notices) : null;
  } catch {
    return null;
  }
}

function Licenses() {
  const [notices, setNotices] = useState<Notices | null | undefined>();
  useEffect(() => {
    let live = true;
    void readNotices().then((value) => live && setNotices(value));
    return () => {
      live = false;
    };
  }, []);
  return (
    <>
      <p>{t("about.licenses.app")}</p>
      <Actions>
        <LinkButton link="license" label={t("about.licenses.text")} />
        <LinkButton link="notice" label={t("about.licenses.terms")} />
      </Actions>
      <h3 className={styles.aboutSheetHeading}>
        {t("about.licenses.thirdParty")}
      </h3>
      {notices === null && (
        <p className={styles.aboutSheetNote}>
          {t("about.licenses.releaseOnly")}
        </p>
      )}
      {notices && (
        <>
          <p className={styles.aboutSheetNote}>
            {t("about.licenses.thirdPartyHint")}
          </p>
          <ul className={styles.aboutNotices}>
            {notices.components.map((item, index) => (
              <Notice key={index} item={item} texts={notices.texts} />
            ))}
          </ul>
        </>
      )}
    </>
  );
}

/** One component; its license text is drawn only while it is open, since
 * hundreds of full licenses would make the dialog slow to open. */
function Notice({
  item,
  texts,
}: {
  item: Notices["components"][number];
  texts: string[];
}) {
  return (
    <li>
      <Disclosure
        label={
          <>
            <span className={styles.aboutNoticeName}>
              {item.name}
              {item.version && <small> {item.version}</small>}
            </span>{" "}
            <span className={styles.aboutNoticeLicense}>{item.license}</span>
          </>
        }
      >
        <pre className={styles.aboutNoticeText}>
          {item.texts.map((index) => texts[index]).join("\n\n")}
        </pre>
      </Disclosure>
    </li>
  );
}

function Details() {
  const [device, setDevice] = useState<string>();
  useEffect(() => {
    let live = true;
    void desktopBridge
      ?.deviceDescription()
      .then((value) => live && setDevice(value))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  const summary = `IsctCompanion ${__APP_VERSION__}${device ? ` · ${device}` : ""}`;
  const copy = () =>
    void navigator.clipboard
      .writeText(summary)
      .then(() => notify.info(t("settings.credentialImport.copied")))
      .catch(() => notify.info(t("settings.otp.copyFailed")));
  return (
    <>
      <p className={styles.aboutSheetNote}>{t("about.details.hint")}</p>
      <dl className={styles.aboutFacts}>
        <dt>{t("settings.about.version")}</dt>
        <dd>{__APP_VERSION__}</dd>
        {device && (
          <>
            <dt>{t("about.details.system")}</dt>
            <dd>{device}</dd>
          </>
        )}
      </dl>
      <Actions>
        <Button variant="subtle" data-setting="copy-details" onClick={copy}>
          {t("settings.schoolAccounts.copy")}
        </Button>
      </Actions>
      {applicationLogs.available() && (
        <>
          <h3 className={styles.aboutSheetHeading}>
            {t("settings.main.applicationLogs")}
          </h3>
          <Actions>
            <Button
              variant="subtle"
              onClick={() => applicationLogs.save(notify.info)}
            >
              {t("settings.main.saveToFile")}
            </Button>
            <Button
              variant="subtle"
              onClick={() => applicationLogs.copy(notify.info)}
            >
              {t("settings.schoolAccounts.copy")}
            </Button>
          </Actions>
        </>
      )}
    </>
  );
}
