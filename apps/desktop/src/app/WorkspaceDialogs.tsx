import { useSettings } from "@app/stores/settings";
import { useEffect, useRef, useState } from "react";
import { dataNoticeDialog } from "@app/features/guide/DataNotice";
import { useWelcome, WelcomeSheet } from "@app/features/guide/guide";
import {
  ConfirmDialogs,
  useConfirmationPending,
  type NoticeDialog,
} from "@app/components/confirm";
import { classGroupDialog } from "@app/pages/courses/ClassGroupPicker";
import { notify, useUndoAvailable } from "@app/stores/notifications";
import { useSurfaceBlocked } from "@app/components/ui/modal-state";
import { useDesktopUpdates } from "./use-desktop-updates";
import { useSync } from "@app/stores/sync";
import { workspaceActions } from "@app/stores/workspace";
import { scheduleQuery } from "@app/api/core-query";
import { tokyoToday, nowIso } from "@app/lib/clock";
import type { ClassGroupChoice } from "@app/lib/model";

export function WorkspaceDialogs({ connected }: { connected: boolean }) {
  const settings = useSettings();
  // Answered here but not yet stored: the notice must not queue again while
  // the write is on its way.
  const [dataNoticeAnswered, setDataNoticeAnswered] = useState(false);
  const needsDataNotice =
    !settings.dataNoticeAcknowledgedAt && !dataNoticeAnswered;
  const [dataNoticeAttempt, setDataNoticeAttempt] = useState(0);
  const [needsWelcome, finishWelcome] = useWelcome();
  const [welcomeOpen, setWelcomeOpen] = useState(false);
  const offer = useDesktopUpdates(true, settings.automaticAppUpdates);
  const blocked = useSurfaceBlocked();
  const undo = useUndoAvailable();
  const confirming = useConfirmationPending();
  const [group, setGroup] = useState<ClassGroupChoice>();
  const sources = useSync().sources;
  const kyomu =
    sources.find((source) => source.source === "kyomu")?.lastUpdated ?? null;
  const lastKyomu = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (!sources.length) return;
    const previous = lastKyomu.current;
    lastKyomu.current = kyomu;
    if (previous === undefined || kyomu === null || kyomu === previous) return;
    let cancelled = false;
    void scheduleQuery({
      kind: "classGroups",
      today: tokyoToday(),
    })
      .then((choices) => {
        if (!cancelled) setGroup(choices.find((choice) => choice.needsChoice));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [kyomu, sources.length]);

  useEffect(() => {
    if (needsWelcome && !welcomeOpen && !blocked && !undo && !confirming) {
      setWelcomeOpen(true);
    }
  }, [needsWelcome, welcomeOpen, blocked, undo, confirming]);

  const acknowledgeDataNotice = () => {
    setDataNoticeAnswered(true);
    void workspaceActions
      .setSettings({
        dataNoticeAcknowledgedAt: nowIso(),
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
          connected={connected}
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
