import { useEffect, useRef, useState } from "react";
import { dataNoticeDialog } from "../components/DataNotice";
import { useWelcome, WelcomeSheet } from "../components/guide";
import {
  ConfirmDialogs,
  useConfirmationPending,
  type NoticeDialog,
} from "../components/confirm";
import { classGroupDialog } from "../pages/courses/ClassGroupPicker";
import { notify } from "../components/notifications/notify";
import { useUndoAvailable } from "../components/notifications/notifications";
import { useSurfaceBlocked } from "../components/ui/modal-state";
import { useDesktopUpdates } from "./useDesktopUpdates";
import { useSync } from "../store/sync";
import { workspaceActions } from "../store/workspace";
import { scheduleQuery } from "../platform/core-query";
import { tokyoDate } from "../lib/civil-date";
import { wallNow } from "../platform/use-clock";
import type { ClassGroupChoice, Workspace } from "../lib/model";

export function WorkspaceDialogs({
  settings,
  update,
  readOnly,
  connected,
  openAccounts,
  openAgents,
  openSync,
}: {
  settings: Workspace["settings"];
  update: (edit: (draft: Workspace) => Workspace) => void;
  readOnly: boolean;
  connected: boolean;
  openAccounts: () => void;
  openAgents: () => void;
  openSync: () => void;
}) {
  // Answered here but not yet stored: the notice must not queue again while
  // the write is on its way.
  const [dataNoticeAnswered, setDataNoticeAnswered] = useState(false);
  const needsDataNotice =
    !readOnly && !settings.dataNoticeAcknowledgedAt && !dataNoticeAnswered;
  const [dataNoticeAttempt, setDataNoticeAttempt] = useState(0);
  const [needsWelcome, finishWelcome] = useWelcome();
  const [welcomeOpen, setWelcomeOpen] = useState(false);
  const offer = useDesktopUpdates(!readOnly, settings.automaticAppUpdates);
  const blocked = useSurfaceBlocked();
  const undo = useUndoAvailable();
  const confirming = useConfirmationPending();
  const [group, setGroup] = useState<ClassGroupChoice>();
  const sources = useSync().sources;
  const kyomu =
    sources.find((source) => source.source === "kyomu")?.lastUpdated ?? null;
  const lastKyomu = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (readOnly || !sources.length) return;
    const previous = lastKyomu.current;
    lastKyomu.current = kyomu;
    if (previous === undefined || kyomu === null || kyomu === previous) return;
    let cancelled = false;
    void scheduleQuery<ClassGroupChoice[]>({
      kind: "classGroups",
      today: tokyoDate(new Date(wallNow())),
    })
      .then((choices) => {
        if (!cancelled) setGroup(choices.find((choice) => choice.needsChoice));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [readOnly, kyomu, sources.length]);

  useEffect(() => {
    if (needsWelcome && !welcomeOpen && !blocked && !undo && !confirming) {
      setWelcomeOpen(true);
    }
  }, [needsWelcome, welcomeOpen, blocked, undo, confirming]);

  const acknowledgeDataNotice = () => {
    setDataNoticeAnswered(true);
    void workspaceActions
      .setSettings({
        dataNoticeAcknowledgedAt: new Date(wallNow()).toISOString(),
      })
      .catch((error) => {
        notify.error(error);
        setDataNoticeAnswered(false);
        setDataNoticeAttempt((attempt) => attempt + 1);
      });
  };
  // The welcome sheet carries the data notice; alone, the notice is only for
  // a device that saw the welcome before acknowledging.
  const automatic: NoticeDialog[] =
    needsWelcome || welcomeOpen
      ? []
      : needsDataNotice
        ? [dataNoticeDialog(dataNoticeAttempt, acknowledgeDataNotice)]
        : [
            ...(group
              ? [
                  classGroupDialog(
                    group,
                    (value) => {
                      setGroup(undefined);
                      void workspaceActions
                        .setClassGroup(group.semester, value)
                        .catch(notify.error);
                    },
                    () => setGroup(undefined),
                  ),
                ]
              : []),
            ...(offer && settings.appUpdateChecks !== false ? [offer] : []),
          ];

  return (
    <>
      {welcomeOpen && (
        <WelcomeSheet
          settings={settings}
          update={update}
          connected={connected}
          openAccounts={openAccounts}
          openAgents={openAgents}
          openSync={openSync}
          noticeNeeded={needsDataNotice}
          close={() => {
            if (needsDataNotice) acknowledgeDataNotice();
            finishWelcome();
            setWelcomeOpen(false);
          }}
        />
      )}
      <ConfirmDialogs automatic={automatic} />
    </>
  );
}
