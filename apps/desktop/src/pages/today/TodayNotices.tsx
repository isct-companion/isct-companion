import { useState } from "react";
import { ChevronDown, ChevronRight, Megaphone } from "lucide-react";
import {
  AnnouncementBody,
  AnnouncementClose,
  AnnouncementIcon,
} from "../../features/announcements/AnnouncementBanners";
import { Stack, Text, UnstyledButton } from "@mantine/core";
import { MoreToggle } from "../../components/ui";
import type { AnnouncementView } from "../../generated/persistence";
import { t } from "../../i18n";
import clsx from "clsx";
import styles from "./today.module.scss";

/** How many show before the rest fold: more would push the day down. */
const SHOWN = 2;

/** One announcement as a strip. Most only have something to say, and say it
 * here in full; one with more text than two lines, or a link, opens in
 * place. */
function Notice({ item }: { item: AnnouncementView }) {
  const [clipped, setClipped] = useState(false);
  const [reading, setReading] = useState(false);
  // A ref, not an effect: the strip turning into a button remounts the text,
  // and the new node has to be the one measured.
  const measured = (node: HTMLElement | null) => {
    if (!node) return;
    const measure = () => setClipped(node.scrollHeight > node.clientHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  };
  const line = (
    <>
      <AnnouncementIcon severity={item.severity} />
      <Text
        component="span"
        size="sm"
        lineClamp={2}
        flex={1}
        miw={0}
        ref={reading ? undefined : measured}
      >
        <b>{item.title}</b>
        {!reading && (
          <>
            {"\u2002"}
            <Text component="span" inherit c="muted">
              {item.body}
            </Text>
          </>
        )}
      </Text>
    </>
  );
  const Chevron = reading ? ChevronDown : ChevronRight;
  return (
    <article className={styles.noticeRow} data-severity={item.severity}>
      <div className={styles.noticeLine}>
        {clipped || reading || item.action ? (
          <UnstyledButton
            className={styles.noticeToggle}
            aria-expanded={reading}
            onClick={() => setReading((value) => !value)}
          >
            {line}
            <Chevron size={14} aria-hidden />
          </UnstyledButton>
        ) : (
          <div>{line}</div>
        )}
        <AnnouncementClose item={item} className={styles.noticeClose} />
      </div>
      {reading && (
        <Stack gap="space3" className={styles.noticeBody}>
          <AnnouncementBody item={item} />
        </Stack>
      )}
    </article>
  );
}

/** The announcements that are not critical, over the next class. The place
 * stays when there are none, so people know where they will appear. */
export function TodayNotices({
  items,
}: {
  items: readonly AnnouncementView[];
}) {
  const [all, setAll] = useState(false);
  if (items.length === 0)
    return (
      <p className={clsx(styles.noticeRow, styles.none)}>
        <Megaphone size={16} aria-hidden />
        {t("today.noNotices")}
      </p>
    );
  return (
    <Stack
      component="section"
      gap="space2"
      align="flex-start"
      mb="space4"
      aria-label={t("today.notices")}
    >
      <div className={styles.noticeList}>
        {(all ? items : items.slice(0, SHOWN)).map((item) => (
          <Notice key={item.id} item={item} />
        ))}
      </div>
      {items.length > SHOWN && (
        <MoreToggle
          open={all}
          count={items.length - SHOWN}
          label={t("announcements.more", { count: items.length - SHOWN })}
          onToggle={() => setAll((value) => !value)}
        />
      )}
    </Stack>
  );
}
