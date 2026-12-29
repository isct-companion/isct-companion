import type { ProjectLink } from "../../generated/persistence";
import { useEffect, useState } from "react";
import {
  Accordion,
  Button,
  Code,
  DataList,
  Group,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import clsx from "clsx";
import { Modal } from "../../components/ui";
import { ExternalCue } from "../../components/ExternalLink";
import { notify } from "../../stores/notifications";
import { t } from "../../i18n";
import { applicationLogs } from "../../platform/application-logs";
import { desktopBridge } from "../../api/native";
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
      <Stack gap="space5" data-sheet={sheet ?? undefined}>
        {sheet === "sources" && <Sources />}
        {sheet === "privacy" && <Privacy />}
        {sheet === "licenses" && <Licenses />}
        {sheet === "details" && <Details />}
      </Stack>
    </Modal>
  );
}

function Sources() {
  return (
    <>
      <Text>{t("about.sources.school")}</Text>
      <Text>{t("about.sources.isctData")}</Text>
      <Text size="sm" c="muted">
        {t("dataNotice.muchOfThisDataIs")}
      </Text>
      <Group gap="space2">
        <LinkButton link="data" label={t("about.sources.open")} />
      </Group>
    </>
  );
}

function Privacy() {
  return (
    <>
      <Text>{t("about.privacy.device")}</Text>
      <Text>{t("about.privacy.credentials")}</Text>
      <Text>{t("about.privacy.backup")}</Text>
      <Text>{t("about.privacy.noServer")}</Text>
      <Group gap="space2">
        <LinkButton link="privacy" label={t("settings.main.privacyPolicy")} />
      </Group>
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
      <Text>{t("about.licenses.app")}</Text>
      <Group gap="space2">
        <LinkButton link="license" label={t("about.licenses.text")} />
        <LinkButton link="notice" label={t("about.licenses.terms")} />
      </Group>
      <Title order={3} mt="space5">
        {t("about.licenses.thirdParty")}
      </Title>
      {notices === null && (
        <Text size="sm" c="muted">
          {t("about.licenses.releaseOnly")}
        </Text>
      )}
      {notices && (
        <>
          <Text size="sm" c="muted">
            {t("about.licenses.thirdPartyHint")}
          </Text>
          {/* A license text is drawn only while it is open: hundreds of them
              would make the dialog slow to open. */}
          <Accordion multiple>
            {notices.components.map((item, index) => (
              <Accordion.Item key={index} value={String(index)}>
                <Accordion.Control>
                  {item.name}{" "}
                  <Text component="span" size="sm" c="muted">
                    {item.version} {item.license}
                  </Text>
                </Accordion.Control>
                <Accordion.Panel>
                  <Code
                    block
                    className={clsx(styles.selectable, styles.aboutNoticeText)}
                  >
                    {item.texts.map((i) => notices.texts[i]).join("\n\n")}
                  </Code>
                </Accordion.Panel>
              </Accordion.Item>
            ))}
          </Accordion>
        </>
      )}
    </>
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
      <Text size="sm" c="muted">
        {t("about.details.hint")}
      </Text>
      <DataList
        size="md"
        labelWidth={96}
        classNames={{ itemValue: styles.selectable }}
      >
        <DataList.Item>
          <DataList.ItemLabel>{t("settings.about.version")}</DataList.ItemLabel>
          <DataList.ItemValue>{__APP_VERSION__}</DataList.ItemValue>
        </DataList.Item>
        {device && (
          <DataList.Item>
            <DataList.ItemLabel>{t("about.details.system")}</DataList.ItemLabel>
            <DataList.ItemValue>{device}</DataList.ItemValue>
          </DataList.Item>
        )}
      </DataList>
      <Group gap="space2">
        <Button variant="subtle" data-setting="copy-details" onClick={copy}>
          {t("settings.schoolAccounts.copy")}
        </Button>
      </Group>
      {applicationLogs.available() && (
        <>
          <Title order={3} mt="space5">
            {t("settings.main.applicationLogs")}
          </Title>
          <Group gap="space2">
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
          </Group>
        </>
      )}
    </>
  );
}
