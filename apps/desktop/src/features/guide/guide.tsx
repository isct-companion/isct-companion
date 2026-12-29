import { nativeOs } from "../../api/desktop-bridge";
import { desktopBridge } from "../../api/native";
import {
  Anchor,
  Button,
  Card,
  Group,
  Popover,
  Stack,
  Text,
} from "@mantine/core";
import { type ContextMenu, Modal, useForwarded } from "../../components/ui";
import { useAppModalOpen } from "../../components/ui/modal-state";
import {
  readLocalStorageValue,
  useHotkeys,
  useLocalStorage,
} from "@mantine/hooks";
import { useLayoutEffect, useState } from "react";
import { ExternalCue } from "../../components/ExternalLink";
import i18n, { t, type MessageKey } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { AppLanguageChoice, ContentLanguageChoice } from "./language-choices";
import styles from "./guide.module.scss";

/**
 * First-run guidance: one welcome sheet, then one-time tips anchored to the
 * control they explain, at most one new tip a day (as TipKit's `.daily` on
 * iOS), so a first session is not a tour. A popover is enough for a single
 * anchored hint; a step-by-step tour library would add a mode the app does
 * not want. What has been seen is a per-device convenience, so it stays in
 * this window's storage and never syncs (the phone has its own tips).
 */
export const GUIDE_KEY = "isct-companion-guide";

/** Every tip, so tests and "Show tips again" can name them all. */
export const TIPS = ["lesson-mark", "timetable-marks"] as const;
export type TipId = (typeof TIPS)[number];

/** `today`: the tip that took the day's one showing, and on which day. */
type GuideState = {
  welcome?: boolean;
  tips?: string[];
  today?: { day: string; tip: string };
};

/** This device's calendar day; the guide is per device, not per campus. */
const localDay = () => new Date().toLocaleDateString("sv");

const stored = { key: GUIDE_KEY, getInitialValueInEffect: false };

function useGuide() {
  const [guide = {}, setGuide] = useLocalStorage<GuideState>(stored);
  // A change starts from what is stored, not from this component's copy: that
  // is behind while its page is hidden, or when another tip just mounted.
  const update = (change: (now: GuideState) => GuideState) =>
    setGuide(change(readLocalStorageValue<GuideState>(stored) ?? {}));
  return [guide, update] as const;
}

/** Clears what this device has seen; the welcome sheet and tips come back. */
export function useResetGuide() {
  const [, setGuide] = useGuide();
  return () => setGuide(() => ({}));
}

/**
 * Shows `text` once, pointing at `children`, after the welcome sheet is
 * done. `children` is the one control the tip explains (a lesson tick, a
 * class block), never the region around it: the tip only fits beside
 * something small, and pointing at the thing is what makes it read. Render
 * the tip only while that control is on screen. The control only anchors
 * the tip; it keeps its own click. Inside a context menu, what that one hands
 * down passes through to the control.
 */
export function GuideTip({
  id,
  text,
  position = "bottom",
  children,
  ...forwarded
}: Omit<React.HTMLAttributes<HTMLElement>, "children"> & {
  id: TipId;
  text: MessageKey;
  position?: "top" | "bottom" | "left" | "right";
  children: React.ComponentProps<typeof ContextMenu>["children"];
}) {
  const [guide, setGuide] = useGuide();
  const day = localDay();
  const due = guide.welcome === true && !guide.tips?.includes(id);
  const free = guide.today?.day !== day || guide.today.tip === id;
  const opened = due && free;
  // The first tip on screen today takes the day's showing, before paint, so
  // a second one mounted with it never flashes.
  useLayoutEffect(() => {
    if (!opened || guide.today?.day === day) return;
    setGuide((current) =>
      current.today?.day === day
        ? current
        : { ...current, today: { day, tip: id } },
    );
  }, [opened, day, id]); // eslint-disable-line react-hooks/exhaustive-deps
  const dismiss = () =>
    setGuide((current) => ({
      ...current,
      tips: [...new Set([...(current.tips ?? []), id])],
    }));
  const covered = useAppModalOpen();
  useHotkeys(opened && !covered ? [["Escape", dismiss]] : []);
  const anchor = useForwarded(children, forwarded);
  return (
    <Popover
      opened={opened}
      position={position}
      withArrow
      arrowSize={10}
      width={260}
      returnFocus={false}
      closeOnClickOutside={false}
      withRoles={false}
    >
      <Popover.Target>{anchor}</Popover.Target>
      <Popover.Dropdown className={styles.guideTip} role="note">
        <Text size="sm">{t(text)}</Text>
        <Group justify="flex-end" mt="space4">
          <Button size="compact-xs" variant="light" onClick={dismiss}>
            {t("guide.gotIt")}
          </Button>
        </Group>
      </Popover.Dropdown>
    </Popover>
  );
}

/** The data notice in one line, its full text behind "View details". Closing
 * the sheet that shows it is the acknowledgement. */
export function DataNoticeLine() {
  const [details, setDetails] = useState(false);
  return (
    <Stack gap="space4" fz="sm" lh="sm" c="muted">
      <Text inherit>
        {t("dataNotice.summary")}{" "}
        {!details && (
          <Anchor
            component="button"
            type="button"
            onClick={() => setDetails(true)}
          >
            {t("dataNotice.viewDetails")}
          </Anchor>
        )}
      </Text>
      {details && (
        <>
          <Text inherit>
            {t("dataNotice.isctcompanionCollectsCalendarsExamTimetables")}
          </Text>
          <Text inherit>{t("dataNotice.muchOfThisDataIs")}</Text>
          <Text inherit>
            {t("dataNotice.ifSomethingIsWrongRight")}{" "}
            <Anchor
              component="button"
              type="button"
              onClick={() =>
                void desktopBridge
                  ?.openFeedbackForm("data", i18n.language)
                  .catch(() => undefined)
              }
            >
              {t("dataNotice.reportADataProblem")}
              <ExternalCue />
            </Anchor>
          </Text>
          <Text inherit>
            {t("dataNotice.isctcompanionIsNotResponsibleFor")}
          </Text>
        </>
      )}
    </Stack>
  );
}

/** One way on from the welcome: what it is for, and where it leads. */
const LinkCard = ({
  title,
  action,
  onClick,
}: {
  title: string;
  action: string;
  onClick: () => void;
}) => (
  <Card
    component="button"
    type="button"
    padding="space5"
    className={styles.linkCard}
    onClick={onClick}
  >
    <Text component="span" fw={600}>
      {title}
    </Text>
    <Text component="span" size="sm" c="accent">
      {action} ›
    </Text>
  </Card>
);

/**
 * Where saved logins travel between devices: to someone about to type them,
 * that another device may have them already; once they are `saved` here, that
 * they can follow to the next one.
 */
export function SyncPrompt({
  saved,
  onClick,
}: {
  saved?: boolean;
  onClick: () => void;
}) {
  return (
    <LinkCard
      title={t(saved ? "syncPrompt.useElsewhere" : "syncPrompt.used")}
      action={t(saved ? "syncPrompt.noRetyping" : "syncPrompt.bringOver")}
      onClick={onClick}
    />
  );
}

/**
 * The first window, one sheet: the two language choices people did not know
 * existed, the data notice in a line, then one way on to the school accounts,
 * one to what another device already has and one to AI agents. Someone who has seen the welcome on this device but
 * not acknowledged the notice (it is stored with the workspace, so a reset
 * clears it) gets the notice alone.
 */
export function useWelcome() {
  const [guide, setGuide] = useGuide();
  return [
    guide.welcome !== true,
    () => setGuide((current) => ({ ...current, welcome: true })),
  ] as const;
}

export function WelcomeSheet({
  settings,
  update,
  connected,
  noticeNeeded,
  close,
  openAccounts,
  openAgents,
  openSync,
}: {
  settings: Workspace["settings"];
  update: (f: (d: Workspace) => Workspace) => void;
  connected: boolean;
  /** The data notice has not been acknowledged: the sheet carries it, and
   * closing the sheet acknowledges it. */
  noticeNeeded: boolean;
  close: () => void;
  openAccounts: () => void;
  openAgents: () => void;
  openSync: () => void;
}) {
  const set = <K extends "locale" | "contentLanguage">(
    key: K,
    value: Workspace["settings"][K],
  ) =>
    update((draft) => {
      draft.settings[key] = value;
      return draft;
    });
  return (
    <Modal
      opened
      onClose={close}
      title={t("common.welcomeToIsctCompanion")}
      // Top-anchored: the language rows rewrap when the language changes,
      // and a centred sheet would slide them under the pointer.
    >
      <Stack>
        <Text size="sm" c="muted">
          {t("common.welcomeIntro")}
        </Text>
        <Group justify="space-between" gap="space8" wrap="nowrap">
          <Text fw={600} size="sm">
            {t("common.appLanguage")}
          </Text>
          <AppLanguageChoice
            value={settings.locale}
            onChange={(locale) => set("locale", locale)}
          />
        </Group>
        <Group justify="space-between" gap="space8" wrap="nowrap">
          <div>
            <Text fw={600} size="sm">
              {t("common.courseAndSyllabusLanguage")}
            </Text>
            <Text size="xs" c="muted">
              {t("guide.canDifferFromTheApp")}
            </Text>
          </div>
          <ContentLanguageChoice
            value={settings.contentLanguage}
            onChange={(language) => set("contentLanguage", language)}
          />
        </Group>
        {nativeOs() === "macos" && (
          <Text size="xs" c="muted">
            {t("widget.addOnMac")}
          </Text>
        )}
        {!connected && (
          <SyncPrompt
            onClick={() => {
              close();
              openSync();
            }}
          />
        )}
        <LinkCard
          title={t("guide.useWithClaudeCodexOr")}
          action={t("guide.connectAnAIAssistantOver")}
          onClick={() => {
            close();
            openAgents();
          }}
        />
        {noticeNeeded && <DataNoticeLine />}
        <Group justify="flex-end" gap="space4">
          {/* Focus starts on the main button, not the close box, so Return
              and Space never dismiss the sheet for good by accident. */}
          <Button
            variant="subtle"
            color="muted"
            data-autofocus={connected || undefined}
            onClick={close}
          >
            {t(connected ? "common.done" : "common.later")}
          </Button>
          {!connected && (
            <Button
              data-autofocus
              onClick={() => {
                close();
                openAccounts();
              }}
            >
              {t("common.connectSchoolAccounts")}
            </Button>
          )}
        </Group>
      </Stack>
    </Modal>
  );
}
