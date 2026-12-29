import type { CSSProperties } from "react";
import { t } from "../../i18n";
import {
  Button,
  Group,
  NavLink,
  ScrollArea,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import { CourseMark } from "../../features/courses/CourseRow";
import type { RecentItem, RecentKind } from "../../generated/persistence";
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
        <NavLink
          component="button"
          type="button"
          h="var(--row)"
          px="space3"
          style={{ "--course": item.color } as CSSProperties}
          leftSection={<CourseMark />}
          label={
            <Group component="span" gap="spaceRowGap" wrap="nowrap" fz="sm">
              <Text component="span" inherit truncate flex={1}>
                {grade
                  ? [item.title, item.grade].filter(Boolean).join(" · ")
                  : item.title}
              </Text>
              <Text component="span" inherit truncate w="32%" c="muted">
                {item.courseTitle}
              </Text>
            </Group>
          }
          rightSection={
            <Text size="xs" w="4.5em" ta="right" c={grade ? "ok" : "muted"}>
              {t(grade ? "common.graded" : "today.material")}
            </Text>
          }
          onClick={() => {
            markSeen?.(item.type, id);
            if (grade) openTask(id);
            else open(item.courseId);
          }}
        />
      </li>
    );
  };
  return (
    <Stack
      component="section"
      gap={0}
      className={styles.weekFeed}
      aria-label={t("today.new")}
      style={{ "--items": items.length } as CSSProperties}
    >
      <Group
        component="header"
        justify="space-between"
        wrap="nowrap"
        flex="none"
        h="var(--head)"
        px="space6"
      >
        <Title order={2} size="h4" c="muted">
          {t("today.new")} · {items.length}
        </Title>
        {markAllSeen && (
          <Button variant="subtle" onClick={markAllSeen}>
            {t("today.markAllAsRead")}
          </Button>
        )}
      </Group>
      <ScrollArea scrollbars="y">
        <Stack component="ul" gap={0} px="space3" pb="space3">
          {items.map(row)}
        </Stack>
      </ScrollArea>
    </Stack>
  );
}
