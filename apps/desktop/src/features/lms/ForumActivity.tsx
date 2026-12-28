import type { CoursePost, LessonItem } from "../../generated/persistence";
import { t } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import type { Material } from "../../lib/model";
import { safeUrl } from "./content";
import { LmsIcon } from "./LmsIcon";
import type { OpenedContent } from "./reading-state";
import { RichContent } from "./RichContent";
import type { ComponentProps } from "react";
import styles from "./lms.module.scss";
import { Button, UnstyledButton } from "@mantine/core";
import clsx from "clsx";
import reader from "../../components/files/reader.module.scss";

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
  locale: string;
  searchText: (id: string) => string;
  open: (content: OpenedContent) => void;
};

export function ForumActivity({
  material,
  item,
  selected,
  locale,
  searchText,
  open,
  ...rich
}: Props) {
  return (
    <article className={styles.lmsInlineActivity}>
      <h4>{material.title}</h4>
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
            <span className={styles.lmsCardType}>
              {formatTimestamp(post.postedAt, locale)}
            </span>
            <strong>{title}</strong>
            <span className={styles.lmsCardExcerpt}>
              {searchText(post.id).slice(0, 140)}
            </span>
            <LmsIcon name="chevron" className={styles.lmsCardArrow} />
          </UnstyledButton>
        );
      })}
      {!item.posts?.length && !item.bodyHtml && (
        <p className={clsx(reader.lmsQuiet, styles.lmsQuiet)}>
          {t("lms.noAnnouncementsYet")}{" "}
          {safeUrl(material.url) && (
            <Button
              variant="subtle"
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
            </Button>
          )}
        </p>
      )}
    </article>
  );
}
