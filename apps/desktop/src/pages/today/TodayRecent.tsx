import type { CSSProperties } from "react";
import { t } from "../../i18n";
import { Button, UnstyledButton } from "@mantine/core";
import type { RecentItem, RecentKind } from "../../generated/persistence";
import clsx from "clsx";
import styles from "./today.module.scss";

/** The new grades and materials under the week, a row each, all in one list
 * that scrolls. A row opens what it names. */
export function TodayRecent({
  items,
  open,
  openTask,
  markSeen,
  markAllSeen,
}: {
  items: readonly RecentItem[];
  open: (courseId: string) => void;
  openTask: (assignmentId: string) => void;
  /** Absent when the workspace is read-only: rows only open. */
  markSeen?: (list: RecentKind, id: string) => void;
  markAllSeen?: () => void;
}) {
  if (items.length === 0) return null;
  const row = (item: RecentItem) => {
    const grade = item.type === "grade";
    const id = grade ? item.assignmentId : item.materialId;
    return (
      <li key={`${item.type}:${id}`}>
        <UnstyledButton
          className={styles.recentRow}
          style={{ "--course": item.color } as CSSProperties}
          onClick={() => {
            markSeen?.(item.type, id);
            if (grade) openTask(id);
            else open(item.courseId);
          }}
        >
          <i aria-hidden />
          <b>
            {grade
              ? [item.title, item.grade].filter(Boolean).join(" · ")
              : item.title}
          </b>
          <span>{item.courseTitle}</span>
          <small className={clsx(grade && styles.graded)}>
            {t(grade ? "common.graded" : "today.material")}
          </small>
        </UnstyledButton>
      </li>
    );
  };
  return (
    <section
      className={styles.weekFeed}
      aria-label={t("today.new")}
      style={{ "--items": items.length } as CSSProperties}
    >
      <header>
        <h2>
          {t("today.new")} · {items.length}
        </h2>
        {markAllSeen && (
          <Button variant="subtle" onClick={markAllSeen}>
            {t("today.markAllAsRead")}
          </Button>
        )}
      </header>
      <ul className={styles.recentList}>{items.map(row)}</ul>
    </section>
  );
}
