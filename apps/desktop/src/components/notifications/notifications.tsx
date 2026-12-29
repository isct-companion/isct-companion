import { useHotkeys } from "@mantine/hooks";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { t } from "@app/i18n";
import {
  trackNativeModals,
  useSurfaceBlocked,
} from "@app/components/ui/modal-state";
import { Affix, Button, Group, Notification } from "@mantine/core";
import {
  closeNotice,
  useNotices,
  type Notice,
} from "@app/stores/notifications";
import styles from "./notifications.module.scss";

const DURATION = 4000;

/** Keeps a single remaining-time countdown across hover/focus and modal/window
 * blocks, so Undo (and feedback) only consume time while visible and usable.
 * Mantine's `useTimeout` starts over each time instead of going on. */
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
    const timer = window.setTimeout(
      () => closeNotice(notice),
      remaining.current,
    );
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
    <Notification
      // The region around it is the live one; an alert here would say it twice.
      role="group"
      withBorder
      radius="lg"
      className={styles.toast}
      classNames={{ description: styles.message }}
      onClose={() => closeNotice(notice)}
      closeButtonProps={{ "aria-label": t("common.close") }}
      data-tone={notice.tone}
      onPointerEnter={() => setPaused(true)}
      onPointerLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
      onKeyDown={(event) => {
        if (event.key === "Escape") closeNotice(notice);
      }}
    >
      <Group justify="space-between" gap="space6" wrap="nowrap">
        <span>{notice.message}</span>
        {notice.action && (
          <Button
            size="compact-xs"
            variant="light"
            color={notice.tone === "error" ? "danger" : undefined}
            onClick={() => {
              if (closeNotice(notice)) notice.action?.run();
            }}
          >
            {notice.action.label}
          </Button>
        )}
      </Group>
    </Notification>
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
  const region = useRef<HTMLDivElement>(null);
  useHotkeys([["F8", () => region.current?.focus()]], []);
  return (
    <Affix
      ref={region}
      withinPortal={false}
      position={{ bottom: "var(--space-8)", left: "50%" }}
      zIndex={500}
      role="region"
      className={styles.region}
      tabIndex={-1}
      aria-label={t("common.notifications")}
      aria-keyshortcuts="F8"
      aria-live={notice?.tone === "error" ? "assertive" : "polite"}
    >
      {notice && (
        <NoticeToast key={notice.revision} notice={notice} blocked={blocked} />
      )}
    </Affix>
  );
}
