import { useHotkeys } from "@mantine/hooks";
import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { useTranslation } from "react-i18next";
import { t } from "../../i18n";
import { trackNativeModals, useSurfaceBlocked } from "../ui/modal-state";
import { Button, CloseButton } from "@mantine/core";
import styles from "./notifications.module.scss";

type Notice = {
  id: string;
  message: string;
  action?: { label: string; run: () => void };
  undo?: boolean;
  /** An error is marked in the danger role; the shape stays the same. */
  tone?: "error";
  revision: number;
};

const DURATION = 4000;
const useNotices = create<{ items: Notice[] }>(() => ({ items: [] }));
let revision = 0;

export const notifications = {
  show(notice: Omit<Notice, "revision">) {
    const entry = { ...notice, revision: ++revision };
    useNotices.setState(({ items }) => ({
      items: [...items.filter((item) => item.id !== entry.id), entry],
    }));
  },
};

function close(notice: Notice) {
  const { items } = useNotices.getState();
  if (!items.includes(notice)) return false;
  useNotices.setState({ items: items.filter((item) => item !== notice) });
  return true;
}

export const useUndoAvailable = () =>
  useNotices(({ items }) => items.some((item) => item.undo));

/** Keeps a single remaining-time countdown across hover/focus and modal/window
 * blocks, so Undo (and feedback) only consume time while visible and usable. */
function NoticeToast({
  notice,
  blocked,
}: {
  notice: Notice;
  blocked: boolean;
}) {
  const remaining = useRef(DURATION);
  const [paused, setPaused] = useState(false);
  useEffect(() => {
    if (blocked) {
      setPaused(false);
      return;
    }
    if (paused) return;
    const start = performance.now();
    const timer = window.setTimeout(() => close(notice), remaining.current);
    return () => {
      window.clearTimeout(timer);
      remaining.current = Math.max(
        0,
        remaining.current - (performance.now() - start),
      );
    };
  }, [notice, paused, blocked]);
  if (blocked) return null;
  return (
    <div
      className={styles.toast}
      data-tone={notice.tone}
      onPointerEnter={() => setPaused(true)}
      onPointerLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
      onKeyDown={(event) => {
        if (event.key === "Escape") close(notice);
      }}
    >
      <span>{notice.message}</span>
      {notice.action && (
        <Button
          size="compact-xs"
          variant="light"
          color={notice.tone === "error" ? "danger" : undefined}
          onClick={() => {
            if (close(notice)) notice.action?.run();
          }}
        >
          {notice.action.label}
        </Button>
      )}
      <CloseButton
        aria-label={t("common.close")}
        onClick={() => close(notice)}
      />
    </div>
  );
}

/** Ours rather than a notification library: one line at a time, Undo first,
 * its countdown held while a dialog, a school page or another window is in
 * front. */
export function Notifications() {
  useTranslation();
  const notice = useNotices(
    ({ items }) => items.find((item) => item.undo) ?? items[0],
  );
  const blocked = useSurfaceBlocked();
  useEffect(trackNativeModals, []);
  useEffect(() => () => useNotices.setState({ items: [] }), []);
  const region = useRef<HTMLElement>(null);
  useHotkeys([["F8", () => region.current?.focus()]], []);
  return (
    <section
      ref={region}
      className={styles.region}
      tabIndex={-1}
      aria-label={t("common.notifications")}
      aria-keyshortcuts="F8"
      aria-live={notice?.tone === "error" ? "assertive" : "polite"}
    >
      {notice && (
        <NoticeToast key={notice.revision} notice={notice} blocked={blocked} />
      )}
    </section>
  );
}
