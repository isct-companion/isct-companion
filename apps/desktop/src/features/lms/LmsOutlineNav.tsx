import type { ComponentProps, RefObject } from "react";
import { Tooltip, UnstyledButton } from "@mantine/core";
import { ContextMenu } from "../../components/ui";
import { t } from "../../i18n";
import { ACTIVITIES, type Section } from "./use-outline-reading";
import styles from "./lms.module.scss";
import clsx from "clsx";

/** The numbered lessons, down the outline's left edge. */
export function LessonRail({
  lessons,
  atIndex,
  current,
  due,
  actions,
  goLesson,
  rail,
}: {
  lessons: Section[];
  /** The lesson the course is at; those before it were held. */
  atIndex: number;
  current?: number;
  due: (lesson: Section) => boolean;
  actions: (lesson: Section) => ComponentProps<typeof ContextMenu>["actions"];
  goLesson: (id: number) => void;
  rail: RefObject<HTMLElement | null>;
}) {
  return (
    <nav
      className={styles.lmsLessonRail}
      aria-label={t("lms.lessons")}
      ref={rail}
    >
      {lessons.map((l, index) => (
        // Which class a lesson was is set from its menu; Core
        // matches every class on its own (slotledger `3eb157`).
        <Tooltip
          key={l.id}
          label={l.title}
          disabled={!l.title}
          position="right"
        >
          <ContextMenu actions={actions(l)}>
            <UnstyledButton
              className={clsx(
                styles.lmsLessonStop,
                atIndex >= 0 && index <= atIndex && styles.held,
                l.id === current && styles.current,
                due(l) && styles.due,
              )}
              aria-current={l.id === current ? "step" : undefined}
              onClick={() => goLesson(l.id)}
            >
              <span className={styles.lmsRailLabel} data-label={l.label}>
                <span>{l.label}</span>
              </span>
            </UnstyledButton>
          </ContextMenu>
        </Tooltip>
      ))}
    </nav>
  );
}

/** The sections without a number and the course's activities. */
export function SectionTabs({
  sections,
  hasActivities,
  current,
  goLesson,
}: {
  sections: Section[];
  hasActivities: boolean;
  current?: number;
  goLesson: (id: number) => void;
}) {
  return (
    <nav className={styles.lmsSectionTabs} aria-label={t("lms.lessons")}>
      {sections.map((section) => (
        <UnstyledButton
          key={section.id}
          className={clsx(
            styles.lmsSectionTab,
            current === section.id && styles.current,
          )}
          aria-current={current === section.id ? "step" : undefined}
          title={section.title}
          onClick={() => goLesson(section.id)}
        >
          {section.title}
        </UnstyledButton>
      ))}
      {hasActivities && (
        <UnstyledButton
          className={clsx(
            styles.lmsSectionTab,
            current === ACTIVITIES && styles.current,
          )}
          aria-current={current === ACTIVITIES ? "step" : undefined}
          onClick={() => goLesson(ACTIVITIES)}
        >
          {t("lms.activities")}
        </UnstyledButton>
      )}
    </nav>
  );
}
