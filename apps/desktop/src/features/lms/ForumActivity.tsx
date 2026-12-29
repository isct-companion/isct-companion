import { useSettings } from "../../stores/settings";
import type { CoursePost, LessonItem } from "../../generated/persistence";
import { t } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import type { Material } from "../../lib/model";
import { safeUrl } from "./content";
import type { OpenedContent } from "./reading-state";
import { RichContent } from "./RichContent";
import type { ComponentProps } from "react";
import styles from "./lms.module.scss";
import { Anchor, Text, Title, UnstyledButton } from "@mantine/core";
import clsx from "clsx";

function postId(item: LessonItem, post: CoursePost) {
  return `announcement:${item.materialId}:${post.id}`;
}

export function openedPost(
  sections: { items: LessonItem[] }[],
  opened?: OpenedContent,
) {
  if (opened?.kind !== "announcement") return;
  for (const section of sections) {
    for (const item of section.items) {
      const post = item.posts?.find((post) => postId(item, post) === opened.id);
      if (post) return post;
    }
  }
}

type Props = Omit<ComponentProps<typeof RichContent>, "html"> & {
  material: Material;
  item: LessonItem;
  selected?: string;
  searchText: (id: string) => string;
  open: (content: OpenedContent) => void;
};

export function ForumActivity({
  material,
  item,
  selected,
  searchText,
  open,
  ...rich
}: Props) {
  const { locale } = useSettings();
  return (
    <article className={styles.lmsInlineActivity}>
      {/* Its posts say what a forum is; one without any needs its name. */}
      {!item.posts?.length && (
        <Title order={4} size="h2">
          {material.title}
        </Title>
      )}
      {item.bodyHtml && <RichContent html={item.bodyHtml} {...rich} />}
      {item.posts?.map((post) => {
        const id = postId(item, post);
        const title = post.title || t("lms.announcement");
        return (
          <UnstyledButton
            className={clsx(
              styles.lmsAnnouncementCard,
              selected === id && styles.selected,
            )}
            key={id}
            onClick={() =>
              open({ id, title, kind: "announcement", url: post.sourceUrl })
            }
          >
            <Text component="span" size="xs" c="muted">
              {formatTimestamp(post.postedAt, locale)}
            </Text>
            <Text component="span" size="md" fw={600}>
              {title}
            </Text>
            <Text component="span" size="md" c="muted" lineClamp={2}>
              {searchText(post.id).slice(0, 140)}
            </Text>
          </UnstyledButton>
        );
      })}
      {!item.posts?.length && !item.bodyHtml && (
        <Text size="sm" c="muted">
          {t("lms.noAnnouncementsYet")}{" "}
          {safeUrl(material.url) && (
            <Anchor
              component="button"
              type="button"
              onClick={() =>
                open({
                  id: `official:${material.url}`,
                  title: material.title,
                  kind: "official",
                  url: material.url,
                })
              }
            >
              {t("common.openInLMS")}
            </Anchor>
          )}
        </Text>
      )}
    </article>
  );
}
