import type { ComponentProps, Ref } from "react";
import {
  Button,
  Group,
  NavLink,
  ScrollArea,
  Stack,
  Tooltip,
} from "@mantine/core";
import { ContextMenu } from "../../components/ui";
import { t } from "../../i18n";
import { ACTIVITIES, type Section } from "./use-outline-reading";
import styles from "./lms.module.scss";
import clsx from "clsx";

/** The numbered lessons, down the outline's left edge. Not Mantine's
 * TableOfContents: it draws its buttons itself, with no place for the tip and
 * the menu around each, and marks the heading nearest to its offset rather
 * than the lesson being read (use-outline-reading.ts). */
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
  rail: Ref<HTMLDivElement>;
}) {
  return (
    <Stack
      component="nav"
      gap={0}
      justify="safe center"
      flex="none"
      w="max-content"
      mih={0}
      py="space6"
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
            <NavLink
              component="button"
              type="button"
              className={clsx(
                styles.lmsLessonStop,
                atIndex >= 0 && index <= atIndex && styles.held,
                due(l) && styles.due,
              )}
              classNames={{
                section: styles.lmsLessonTick,
                body: styles.lmsLessonBody,
              }}
              color="accent"
              active={l.id === current}
              aria-current={l.id === current ? "step" : undefined}
              onClick={() => goLesson(l.id)}
              leftSection={<span />}
              label={
                <span className={styles.lmsRailLabel} data-label={l.label}>
                  <span>{l.label}</span>
                </span>
              }
            />
          </ContextMenu>
        </Tooltip>
      ))}
    </Stack>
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
  const tab = (id: number, title: string) => (
    <Button
      key={id}
      size="compact-xs"
      radius="xl"
      variant="light"
      color={current === id ? "accent" : "muted"}
      aria-current={current === id ? "step" : undefined}
      onClick={() => goLesson(id)}
    >
      {title}
    </Button>
  );
  return (
    <nav aria-label={t("lms.lessons")}>
      <ScrollArea type="never" scrollbars="x">
        <Group gap="space2" wrap="nowrap" px="space6" pb="space4">
          {sections.map((section) => tab(section.id, section.title))}
          {hasActivities && tab(ACTIVITIES, t("lms.activities"))}
        </Group>
      </ScrollArea>
    </nav>
  );
}
